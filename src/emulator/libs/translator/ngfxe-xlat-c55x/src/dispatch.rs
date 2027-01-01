// SPDX-License-Identifier: MPL-2.0

//! **The dispatcher**: translated blocks run in place of the core's steps where a block may be entered, within a
//! budget; the interpreter, the reference, runs everywhere else.
//!
//! - **Entry** ([`Dispatcher::try_run`]): the core between bundles with nothing pending
//!   (`ngfxe_cpu_c55x::Lead3::block_ready`) and in the steady state blocks assume ([`crate::front::entry_state`]); the
//!   pc not given up; the variant for (pc, key) found or made; its bytes hashed again if the code epoch moved; its
//!   first segment within the budget.
//! - **Linking**: an exit whose pc and key are known at translation is linked, when first taken, to its successor,
//!   which then runs with no state check, key or lookup (a block that ends normally writes no status register,
//!   interrupt register or input). A link dies with its target ([`crate::cache::Ref`]'s generation).
//! - **The budget**, in bundles or cycles (`front::Unit`; cycles under run-ahead), is what a run may cover before the
//!   world can change behind the core. A block is entered only with room for its first segment and checks again every
//!   segment and loop iteration, so it never passes the budget.
//! - **Code pages**: the frame's [`crate::frame::CODE`] attributes copy the core's pre-decode pages
//!   (`Lead3::code_pages`). A write there is the interpreter's, which drops the decoded code it changes; a flush of the
//!   core's cache drops every block.
//! - **Resume points** ([`Caps::resumes`](ngfxe_xlat::exec::Caps::resumes)): a block may also be entered at a bundle
//!   inside it where a side exit left it, once the state is back to what the code there takes as known.
//!
//! The submodules hold the methods by concern: `blocks` (the core's side), `offer`, `entry`, `run`, `exits`, `links`,
//! `making`, `census` (diagnostics) and `records` (the entry records).

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_cpu_c55x::xlat::{CodeEpoch, OfferFilter};
use ngfxe_cpu_c55x::{C55xBus, Lead3, Step};

use crate::cache::{Cache, Limits, Ref, span_hash};
use crate::frame::{CODE, Cells, Frame, GRANULE_WORDS, Geometry, PAGE_GRANULES, Ram64K, SAVE, SLOW};
use crate::front::{self, Key, entry_state};
use crate::{C55x, Ctx, Job, Made};
use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::exec::{Executor, LATER, Link, MAKINGS};
use ngfxe_xlat::util::FxMap;
use records::{K_BLOCK, K_COLD, K_DIRECT, K_EMPTY, K_FAILED, K_MAKING, Looker, R_CHECKS, R_IO, RECS, Rec, rec_slot};

mod blocks;
mod census;
mod close;
mod entry;
mod exits;
mod links;
mod making;
mod offer;
mod records;
mod run;
mod store;
pub use store::{Record, records_bytes, records_of};

pub(crate) use making::make_job;

/// What a bus lends a block: the internal RAM's data words as big-endian bytes (at least [`Geometry::WINDOW_BYTES`]),
/// the memory [`C55xBus::read`] and [`C55xBus::write`] serve on plain pages (others are [`SLOW`],
/// [`Dispatcher::mark_slow`]), and its ports.
pub trait Ram {
    /// Calls `f` with the internal RAM's bytes and the ports (an adapter the bus may build for the call).
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn crate::Ports));

    /// Counts the internal RAM words a block read and wrote through the lent bytes as bus accesses (for a bus that
    /// counts them). Nothing by default.
    fn counted(&mut self, reads: u64, writes: u64) {
        let _ = (reads, writes);
    }

    /// Whether fetching program bytes `[lo, hi)` now ([`C55xBus::fetch`]) would leave no trace on the bus (a busy
    /// die's status, a bank another master holds); the translator decodes ahead and hashes code. True by default.
    fn fetch_quiet(&mut self, lo: u32, hi: u32) -> bool {
        let _ = (lo, hi);
        true
    }

    /// Which run of the core this is and why the machine started it, for the census of chain starts
    /// ([`DispatchOptions::diag_ends`]). `None` by default.
    fn run_start(&self) -> Option<(u64, &'static str)> {
        None
    }
}

/// Marks a block's bytes in `core` as code, and behind each run of them the
/// [`FETCHED_WINDOW`](ngfxe_cpu_c55x::tripwire::FETCHED_WINDOW): a write there is the interpreter's, which counts the
/// trip.
fn mark_block<B: C55xBus>(core: &mut Lead3<B>, span: &[(u32, u32)]) {
    for &(lo, hi) in span {
        core.mark_code(lo, hi + ngfxe_cpu_c55x::tripwire::FETCHED_WINDOW);
    }
}

/// Whether the program's bytes at `pc` are other than `was` (no, where a fetch now would leave a trace).
fn changed<B: C55xBus + Ram>(bus: &mut B, pc: u32, was: &[u8]) -> bool {
    let mut now = alloc::vec![0u8; was.len()];
    bus.fetch_quiet(pc, pc.wrapping_add(was.len() as u32)) && (bus.fetch(pc, &mut now) != was.len() || now != was)
}

/// [`span_hash`] of `span` when all of it is quiet to fetch ([`Ram::fetch_quiet`]), else `None`.
fn quiet_hash<B: C55xBus + Ram>(bus: &mut B, span: &[(u32, u32)]) -> Option<u64> {
    span.iter()
        .all(|&(lo, hi)| bus.fetch_quiet(lo, hi))
        .then(|| span_hash(bus, span))
}

/// How the dispatcher works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DispatchOptions {
    /// How blocks are made.
    pub front: front::FrontOptions,
    /// What the cache keeps.
    pub limits: Limits,
    /// The meetings of a (pc, key) with no block before it is translated (1: at once).
    pub hot: u32,
    /// Run linked successors within one call (else one block a call: the lockstep's grain).
    pub chain: bool,
    /// Keep each block's IR (diagnostics).
    pub keep_ir: bool,
    /// A diagnostic: side exits counted by where their guard was made.
    pub diag_sides: bool,
    /// The cold filter: a pc with no block is counted whatever its key and refused at once until hot (with
    /// [`DispatchOptions::hot`] above 1); else each (pc, key) counts alone.
    pub cold: bool,
    /// With `front::IoMode::FirstBundle`, only the I/O bundle is held to the step's edge: a block is entered there only
    /// before the edge, then runs to the run's limit (an event ends it after that bundle). Off: it and every block after
    /// it in the chain stay before the edge.
    pub edge_first: bool,
    /// A diagnostic: chains that ended where no block leads, counted by why.
    pub diag_ends: bool,
    /// Links checked at run time: an end whose successor's key the exit leaves open is linked with checks of those
    /// key bits (`Dispatcher::next_linked`).
    pub dynamic_links: bool,
    /// Side exits followed: a guard that failed at a known pc leaves the interpreter's state with the entry's checks
    /// unchanged (a bundle that changes them ends its block), so the chain goes on to the variant the entry record holds
    /// there, as the core's next offer would (`Dispatcher::next_linked`).
    pub follow_sides: bool,
    /// Links set in the blocks' code when the executor follows them ([`Caps::chains`](ngfxe_xlat::exec::Caps::chains)).
    pub links_in_code: bool,
    /// Blocks made off the machine's thread, from copies, when the executor runs jobs there
    /// ([`Caps::makes_away`](ngfxe_xlat::exec::Caps::makes_away)); the interpreter runs meanwhile.
    pub away: bool,
    /// The makings away at most ([`DispatchOptions::away`]): a place just hot beyond them is asked again after [`LATER`]
    /// meetings more, so of many places hot at once those met most come first. A warm start makes thousands hot from the
    /// start, and one maker takes them in turn. 0: no limit, nor where the answers come late
    /// ([`Caps::answers_soon`](ngfxe_xlat::exec::Caps::answers_soon)).
    pub makings: u32,
    /// A diagnostic: the report names this many hottest blocks, with their IR ([`DispatchOptions::keep_ir`]).
    pub dump_hot: u32,
    /// A warm start's blocks made ahead, after the run's first making, where the executor makes blocks away: at most
    /// this many in flight, so the run's own makings wait behind few; 0: none.
    pub warm_ahead: u32,
    /// The least of the core's time, in its clock's ticks, from one of those makings to the next, so that a long profile
    /// is made over seconds of the machine's time and not at once beside its start; 0: as they come back.
    pub warm_every: u64,
    /// Offers with fewer cycles than this left before the run's limit are refused at once (a chain start costs about
    /// ten interpreted bundles); 0: none.
    pub min_start: u32,
    /// An exit whose link names a resume point closed since (`cache::Cache::close_resume`) looks its successor up
    /// again.
    pub relink_closed: bool,
    /// A block about to be dropped as useless is first tried with every pass counted (`close`).
    pub close_trial: bool,
    /// Links in the code check a register wider than 32 bits (an accumulator a resume point's code takes as known), in
    /// two halves; off, the dispatcher follows such a link itself.
    pub wide_checks: bool,
    /// The run loop's lookup (`records::Looker`) goes on wherever the dispatcher would from the entry records: after
    /// a side exit at a known pc, to a resume point, to a block with entry checks of its own, to one that reaches the
    /// I/O space before the step's edge, and at a chain point whose link the code can't hold; off, only at an end whose
    /// ways are all set, to a plain block's start.
    pub look_far: bool,
}

/// What an offer's checks made (`Dispatcher::offer`): the state's key, its entry record's place ([`rec_slot`]), and
/// whether every key at the pc is hot ([`HOT_PC`]). Lent on, not copied.
#[derive(Clone, Copy, Debug)]
struct Pre {
    key: Key,
    slot: usize,
    fresh: bool,
}

/// Where a run begins: a variant and its entry (0 its start, `n` its `n`-th resume point).
type Entry = (Ref, u16);

/// **An [`Entry`] as a chain's functions hand it on**: the reference as one word ([`Ref::bits`], never 0 for a live block:
/// 0 is none) and the entry, each written whole and read whole. The processor hands a load only what one store wrote;
/// two halves stored apart and loaded as one word wait until both have reached the cache, at each step of a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    block: u64,
    at: u32,
}

impl Found {
    /// No block.
    const NONE: Found = Found { block: 0, at: 0 };

    /// `e`, handed on.
    #[inline(always)]
    const fn of(e: Entry) -> Found {
        Found {
            block: e.0.bits(),
            at: e.1 as u32,
        }
    }

    /// The entry handed on (of a block: not [`Found::NONE`]).
    #[inline(always)]
    const fn entry(self) -> Entry {
        (Ref::from_bits(self.block), self.at as u16)
    }

    /// The entry handed on, if it names a block.
    #[inline(always)]
    const fn get(self) -> Option<Entry> {
        if self.block == 0 { None } else { Some(self.entry()) }
    }
}

/// Why a chain of the dispatcher's ended ([`Stats::ends`]).
pub const ENDS: [&str; 13] = [
    "a side exit",
    "an end after a bundle that changed the entry's checks",
    "an end whose pc the block computed",
    "an end whose successor's key is unknown at translation",
    "an end with no block at its target (any missing successor when diagnostics are off)",
    "an end whose successor's first segment exceeds the budget",
    "a block that met an event (the bus wants the core back)",
    "a block whose entry checks refused the state",
    "a budget shorter than a block's first segment",
    "a block's code not compiled yet",
    "a block's bytes changed or unreadable now",
    "a block that left at its first bundle",
    "a block that reaches the I/O space past the step's edge",
];

impl Default for DispatchOptions {
    fn default() -> DispatchOptions {
        DispatchOptions {
            front: front::FrontOptions::default(),
            limits: Limits::default(),
            hot: 1,
            chain: true,
            keep_ir: false,
            diag_sides: false,
            cold: true,
            edge_first: true,
            diag_ends: false,
            dynamic_links: true,
            follow_sides: true,
            links_in_code: true,
            away: true,
            makings: MAKINGS,
            dump_hot: 0,
            warm_ahead: 32,
            warm_every: 0,
            min_start: 8,
            relink_closed: true,
            wide_checks: true,
            look_far: true,
            close_trial: false,
        }
    }
}

/// What the dispatcher did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Blocks entered, linked ones included.
    pub entries: u64,
    /// Entries at a resume point.
    pub resumed: u64,
    /// Useless blocks' trials begun ([`DispatchOptions::close_trial`]).
    pub trials: u64,
    /// Those they passed.
    pub trials_kept: u64,
    /// Entries through a link.
    pub linked: u64,
    /// Entries through links the blocks' code followed (among [`Stats::linked`]).
    pub hops: u64,
    /// Entries the run loop's lookup found (among [`Stats::hops`]).
    pub lookups: u64,
    /// First looks that took the slow path: with no entry record, and with one that was not enough.
    pub slow: [u64; 2],
    /// Links set in the blocks' code.
    pub links_set: u64,
    /// Links made with checks of the state (the exit leaves their target's key open).
    pub dynamic: u64,
    /// Side exits followed to the variant the entry record held, by the dispatcher ([`DispatchOptions::follow_sides`])
    /// or in the run ([`DispatchOptions::look_far`]).
    pub side_follows: u64,
    /// Those followed in the run.
    pub side_looks: u64,
    /// Lookups of an exit's successor that found nothing, and those not made again: the exit's last found nothing for
    /// the same key and pc, with nothing placed at the pc and the code epoch the same since (`miss_mark`).
    pub misses: [u64; 2],
    /// Exits relinked past a closed resume point ([`DispatchOptions::relink_closed`]).
    pub relinks_closed: u64,
    /// Links checked at run time swapped with their exit's other successor, no lookup made.
    pub swapped: u64,
    /// The machine's steps a chain crossed itself before a block that reaches the I/O space.
    pub crossed: u64,
    /// Why the dispatcher's chains ended (a diagnostic), by [`ENDS`]' reasons.
    pub ends: [u64; ENDS.len()],
    /// How a chain's first block was found: entry table, cache, resume point, made.
    pub firsts: [u64; 4],
    /// Exits by kind: not the variant (site 0), the end, a side exit.
    pub exits: [u64; 3],
    /// Bundles run by blocks.
    pub steps: u64,
    /// Instructions retired by blocks.
    pub instrs: u64,
    /// Blocks made.
    pub translated: u64,
    /// Translations that failed at their first bundle.
    pub failed: u64,
    /// IR instructions made.
    pub ir: u64,
    /// Content checks made (a block's bytes hashed again after the code epoch moved).
    pub verified: u64,
    /// Blocks dropped by a content check.
    pub dropped: u64,
    /// Flushes of the core's code met (every block dropped each time).
    pub flushes: u64,
    /// Makings handed off the machine's thread ([`DispatchOptions::away`]), rounds included.
    pub jobs: u64,
    /// Makings made again with more bundles decoded ([`Made::More`]).
    pub rounds: u64,
    /// Blocks made off the machine's thread and taken into the cache.
    pub made_away: u64,
    /// Makings that came back after a flush of the core's code (dropped).
    pub stale_jobs: u64,
    /// Makings put off, enough of them away ([`DispatchOptions::makings`]).
    pub put_off: u64,
    /// Blocks taken from a store ([`Dispatcher::preload`]), compiled and held to be checked at their first entry.
    pub loaded: u64,
    /// A store's records it could not read back (another build's bytes): left to be made as they turn hot.
    pub unread: u64,
    /// A warm start's makings handed off ahead of their first meeting ([`DispatchOptions::warm_ahead`]).
    pub warm_ahead: u64,
    /// Lines the blocks' fetches missed and filled (`front::fill_here`).
    pub fills: u64,
    /// Links the dispatcher followed after a target refused the state (`Dispatcher::relink`).
    pub relinked: u64,
    /// Offers refused with fewer than [`DispatchOptions::min_start`] cycles left before the run's limit.
    pub short: u64,
    /// Why no block ran, by reason (counted in calls of [`Dispatcher::try_run`] that ran none).
    pub why: Vec<(&'static str, u64)>,
}

/// **The dispatcher**: its executor, its cache, the frame its blocks run with, for a DSP whose internal RAM is `R`'s.
pub struct Dispatcher<E: Executor<C55x<R>>, R: Geometry = Ram64K> {
    /// The executor.
    pub exec: E,
    /// The cache.
    pub cache: Cache<E::Code>,
    /// The frame (its page attributes the guards read).
    pub frame: Box<Frame<R>>,
    /// The options.
    pub opts: DispatchOptions,
    /// The counts.
    pub stats: Stats,
    /// Why no block ran, by reason (most recent first: a failure repeats its reason).
    why: Vec<(&'static str, u64)>,
    /// The core's code pages over the internal RAM as last copied.
    code_bits: R::CodeBits,
    /// The core's code epoch as last met.
    epoch: CodeEpoch,
    /// The core's count of marked pages as last met (`Lead3::code_marks`); [`u64::MAX`]: none yet of this core.
    marks: u64,
    /// The entry records ([`RECS`], [`Rec`]): one cache line per (pc, key), so an offer reads one line.
    recs: Vec<Rec>,
    /// The entry record whose [`Rec::handle`] the next run fills (`usize::MAX`: none).
    fill_handle: usize,
    /// The reasons a slot of the entry table names ([`Seen::Failed`]).
    whys: Vec<&'static str>,
    /// Whether the core's configuration is one the translator models (checked once: a core's knobs are fixed).
    cfg_ok: Option<bool>,
    /// The side exits by where their guard was made ([`DispatchOptions::diag_sides`]).
    sides: FxMap<usize, (Option<&'static core::panic::Location<'static>>, u8, u64)>,
    /// The core's instruction cache's changes the frame's mirror follows (`ICache::changes`; `u64::MAX`: none yet).
    cache_seen: u64,
    /// Meetings of each (pc, key) with no block, in [`HEAT`] counters by hash (apart from the entry table, whose slots a
    /// busy run reuses).
    heat: Vec<u16>,
    /// A warm start's profile ([`ngfxe_cpu_c55x::xlat::Blocks::warm_from`]), kept for the profile's union and the
    /// report.
    warm_profile: Vec<crate::cache::ProfileEntry>,
    /// The next warm-start entry to hand off ahead ([`DispatchOptions::warm_ahead`]), and whether the run has handed
    /// off a making yet; the core's time at the last one ([`DispatchOptions::warm_every`]).
    warm_next: usize,
    warm_go: bool,
    warm_at: u64,
    /// The cold filter ([`OfferFilter`]): a meeting count or mark per pc, read first by every offer so cold code is
    /// refused at once. Lent to the core's runs ([`ngfxe_cpu_c55x::xlat::Blocks::lend_filter`]); `spare` holds its
    /// place.
    filter: Box<OfferFilter>,
    spare: Option<Box<OfferFilter>>,
    /// The links in the blocks' code: their generation ([`ngfxe_xlat::frame::Head::link_gen`]) and, by token, what
    /// each of this generation's links joins.
    link_gen: u64,
    tokens: Vec<(Ref, u16, Entry)>,
    /// This generation's links into each entry, by token (`Dispatcher::unlink_into`).
    incoming: FxMap<Entry, Vec<u32>>,
    /// The executor follows links in its code ([`Caps::chains`](ngfxe_xlat::exec::Caps::chains)).
    exec_chains: bool,
    /// [`Caps::link_ways`](ngfxe_xlat::exec::Caps::link_ways), 1 or 2 ([`Dispatcher::ways`]).
    exec_ways: usize,
    /// Why the pcs chains ended at had no block ([`DispatchOptions::diag_ends`]).
    end_whys: FxMap<&'static str, u64>,
    /// The (pc, key)s whose block was dropped as useless, with the code epoch's writes then: refused while no code
    /// changed (the entry table alone forgets them, and ~40 % of a long call's blocks would be made again).
    useless: FxMap<(u32, u64), u32>,
    /// The executor makes blocks off the machine's thread ([`DispatchOptions::away`],
    /// [`Caps::makes_away`](ngfxe_xlat::exec::Caps::makes_away)).
    exec_away: bool,
    /// The makings away come back within a run ([`Caps::answers_soon`](ngfxe_xlat::exec::Caps::answers_soon)), as the
    /// executor said at the last one.
    soon: bool,
    /// The makings in flight by job id, and each (pc, key hash) to its id.
    jobs: FxMap<u64, Making>,
    making: FxMap<(u32, u64), u64>,
    next_job: u64,
    /// What came back, held between two asks (its allocation kept).
    back: Vec<(u64, Made, Option<E::Code>)>,
    /// The mirror's blocks a run's fills changed, as handed back (its allocation kept).
    filled: Vec<(u8, u16, u8)>,
    /// The local time a run-ahead chain's runs may cross steps to (`crate::frame::Cross`); 0 none.
    cross_limit: u64,
    /// Why the dispatcher followed a link itself (a diagnostic).
    followed: FxMap<&'static str, u64>,
    /// The frontend's census (a diagnostic, [`DispatchOptions::diag_ends`]).
    census: Box<Census>,
    /// The next place in the order of first use ([`crate::cache::Variant::first`]).
    first_seq: u32,
    /// Writes a block's wire bytes, while records are kept for a store ([`Dispatcher::record`]).
    recorder: Option<store::PutBlock>,
    /// Reads a record's block back ([`Dispatcher::preload`]).
    decoder: Option<store::GetBlock>,
    /// A store's records not taken in yet, in the order of first use ([`Dispatcher::preload`]), and how many wait at
    /// each pc.
    pending: alloc::collections::VecDeque<Record>,
    pending_at: FxMap<u32, u32>,
    /// In a run apart ([`Dispatcher::private_run`]): the granules whose [`SAVE`] it cleared, each saved by the run's bus
    /// ([`ngfxe_cpu_c55x::C55xBus::take_saved`]), to hold it again at the run's end. `None` outside such a run.
    private: Option<Vec<u32>>,
    /// The granules of each range of words watched ([`Dispatcher::watch`]), none of them empty.
    watched: Vec<core::ops::Range<u32>>,
    /// The reasons read back with them.
    reasons: ngfxe_xlat::wire::Reasons,
}

/// The frontend's census: chains ended and offers refused where a translation failed, by reason and rows. Boxed to keep
/// the dispatcher small (tests hold it on their stack).
#[derive(Default)]
struct Census {
    /// The chains that ended at a bundle the frontend gave up, and the offers refused there, by line.
    end_rows: FxMap<CensusLine, u64>,
    offer_rows: FxMap<CensusLine, u64>,
    /// For chains ended at a computed pc: why that pc had no block.
    computed_whys: FxMap<&'static str, u64>,
    /// The chain starts by cause: a run's start ([`Ram::run_start`]) or how the chain before ended ([`ENDS`]).
    starts: FxMap<CensusStart, u64>,
    /// The run the last chain start was counted in, and how the last chain that ran ended.
    last_run: u64,
    last_end: CensusStart,
    /// Why the dispatcher's lookup after a refusal found nothing to follow, and the refused blocks by the field of
    /// their first entry check.
    relink_why: &'static str,
    refused_fields: FxMap<&'static str, u64>,
    /// Whether the refusal being looked past came at a link in the code.
    relink_code: bool,
}

/// A chain start's cause in the census ([`Census::starts`]): the cause and its detail (empty where it has none).
type CensusStart = (&'static str, &'static str);

/// [`Census::starts`]' cause of a chain that began a run of the core.
const RUN_START: &str = "a run of the core began";

/// A census line: a failure's reason and the bundle's first and second rows.
type CensusLine = (&'static str, &'static str, &'static str);

/// A block's making in flight.
struct Making {
    pc: u32,
    key: Key,
    snap: ngfxe_cpu_c55x::Regs,
    starts: Vec<u32>,
    round: u8,
    epoch: CodeEpoch,
    /// The first of the bytes copied at `pc`.
    first: Vec<u8>,
    /// The cold filter's counters it set to [`MAKING_PC`], with their old values.
    held: Vec<(usize, u16)>,
}

/// The offers between two asks for the blocks made away ([`Executor::made`]): asking every offer costs more than a block
/// coming back a few offers late.
const POLL: u32 = 64;
/// The most rounds a making takes before it is made from the bundles it has ([`Made::More`]).
const ROUNDS: u8 = 4;
/// The bundles decoded from each address a making starts from: a block's longest, and a few.
const RUN: u32 = 72;
/// Why no block ran: it is being made off the machine's thread.
const MAKING: &str = "block being made off the machine's thread";
/// Why no block ran: enough blocks are being made, and this one's turn comes later.
const LATER_WHY: &str = "put off: enough blocks being made";
/// Why no block ran: the pc is not hot yet.
const NOT_HOT: &str = "not hot yet";
/// Why no block ran: the core is mid-step (`Lead3::block_ready`).
const NOT_READY: &str = "not enterable: core mid-step (stop, pending reset or stall, breakpoint)";

/// Why a making gave no block now ([`Dispatcher::make`], [`Dispatcher::make_away`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Miss {
    /// Its block being made off the machine's thread ([`MAKING`]).
    Making,
    /// Put off, enough others being made ([`DispatchOptions::makings`]).
    Later,
    /// Its first bundle cannot be fetched quietly now ([`front::LOUD`]): tried again later.
    Loud,
    /// Its translation failed, for this reason.
    Failed(&'static str),
}

impl Miss {
    /// The front end's refusal `why` as a miss: a loud fetch, else a failure.
    fn of(why: &'static str) -> Miss {
        if why == front::LOUD {
            Miss::Loud
        } else {
            Miss::Failed(why)
        }
    }

    /// The reason no block ran, as the counts take it.
    const fn why(self) -> &'static str {
        match self {
            Miss::Making => MAKING,
            Miss::Later => LATER_WHY,
            Miss::Loud => front::LOUD,
            Miss::Failed(why) => why,
        }
    }
}

use ngfxe_xlat::exec::{LINK_CHECKS, LINK_FETCHED};

/// The most links in the code a generation holds; past it the generation moves.
const TOKENS: usize = 1 << 16;

/// Why a (pc, key) whose block was dropped as useless has none ([`Dispatcher::useless`]).
const USELESS: &str = "a block that left at its first bundle in most runs";

/// A cold filter's counter whose pcs are hot: met [`DispatchOptions::hot`] times with no block.
const HOT_PC: u16 = OfferFilter::HOT;
/// A cold filter's counter whose pcs hold a block or a resume point.
const BLOCK_PC: u16 = OfferFilter::BLOCK;
/// A cold filter's counter whose pcs lie in a block being made away: refused until it is back, so the interpreter
/// running those bundles starts no block at each.
const MAKING_PC: u16 = OfferFilter::MAKING;
/// The cold filter's counts stay below this, under its marks ([`HOT_PC`], [`BLOCK_PC`], [`MAKING_PC`]).
const COUNTS_BELOW: u16 = OfferFilter::COUNTS_BELOW;

/// The cold filter's counter of `pc` ([`OfferFilter::slot`]): a 32-byte stretch of program shares one cache line (a
/// line per pc cost ~2 % of a call).
#[inline]
const fn cold_slot(pc: u32) -> usize {
    OfferFilter::slot(pc)
}

/// The heat counters' count (a power of two).
const HEAT: usize = 1 << 16;

/// What a (pc, key) met last led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    /// Nothing yet.
    Empty,
    /// This variant at this entry (its entry checks checked at each entry).
    Block(Ref, u16),
    /// Not hot yet ([`DispatchOptions::hot`]).
    Cold,
    /// A block of its own wanted: a resume point here needed more budget than the state had.
    Direct,
    /// Failed or given up, for the reason at this index, at these code-epoch writes (tried again once code changed).
    Failed(u16, u32),
    /// Its block being made off the machine's thread ([`DispatchOptions::away`]).
    Making,
}

/// **The miss memo's mark** ([`crate::cache::Exit::miss`]) of a lookup at `pc` for `key` that found nothing: the
/// variants and resume points placed at `pc` then ([`Cache::placed_at`]) and the code epoch then in its upper half, a
/// hash of the key and the pc in its lower; never 0. The lookup is not made again while the mark stands: a block placed
/// at `pc` moves it, and so does a move of the code epoch (which drops every link in the code too), another key or
/// another pc; a block placed at another pc does not.
#[must_use]
pub(crate) fn miss_mark(placed: u32, epoch: CodeEpoch, key: Key, pc: u32) -> u64 {
    let moved = epoch.writes.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ epoch.flushes.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    let hi = u64::from(placed) ^ (moved >> 32);
    let lo = (key.hash() ^ u64::from(pc).wrapping_mul(0x1656_67B1_9E37_79F9)) >> 32;
    (hi << 32) | lo | 1
}

/// Whether the frame's mirror of the instruction cache holds each of `blocks` (`front::ResumeSite::fetched`).
fn holds<R: Geometry>(frame: &Frame<R>, blocks: &[(u8, u16, u8)]) -> bool {
    blocks.iter().all(|&(i, tag, lines)| {
        frame.guest.ctag.get(usize::from(i)) == Some(&tag)
            && frame
                .guest
                .cvalid
                .get(usize::from(i))
                .is_some_and(|v| v & lines == lines)
    })
}

/// The pages whose bits are set in `words` (the code-page bitmap: one bit per 256-byte page, the internal RAM's first).
fn marked(words: &[u64]) -> impl Iterator<Item = usize> {
    let rest = |w: u64| (w != 0).then_some(w);
    words.iter().enumerate().flat_map(move |(i, &w)| {
        core::iter::successors(rest(w), move |w| rest(w & (w - 1))).map(move |w| i * 64 + w.trailing_zeros() as usize)
    })
}

impl<E: Executor<C55x>> Dispatcher<E> {
    /// A translator over executor `exec`, for the 64 K preset.
    #[must_use]
    pub fn new(exec: E, opts: DispatchOptions) -> Dispatcher<E> {
        Dispatcher::of(exec, opts)
    }
}

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// A translator over executor `exec`, for a DSP whose internal RAM is `R`'s.
    #[must_use]
    pub fn of(exec: E, mut opts: DispatchOptions) -> Dispatcher<E, R> {
        // the fast path's pages are the geometry's, whatever was asked; past page 0 every read asks its granule
        opts.front.pages = R::DATA_PAGES as u8;
        opts.front.slow_pages |= R::DATA_PAGES > 1;
        // resume points only for an executor that runs them; the clean-up's width rules only for one that gains
        let caps = exec.caps();
        opts.front.resumes &= caps.resumes;
        opts.front.widths &= caps.widths;
        let exec_chains = caps.chains;
        let exec_ways = usize::from(caps.link_ways).clamp(1, 2);
        let exec_away = caps.makes_away;
        let mut frame: Box<Frame<R>> = Frame::new();
        frame.head.link_gen = 1;
        // blocks for runs apart: every granule holds `SAVE` but those a run apart in progress has saved
        if opts.front.bus.has(front::BusRules::PRIVATE_RUNS) {
            for a in frame.guest.attr.cells_mut().iter_mut() {
                *a |= SAVE;
            }
        }
        let filter = Box::new(OfferFilter::new(
            opts.hot,
            opts.cold,
            opts.front.unit == front::Unit::Cycles,
            opts.min_start,
            POLL,
        ));
        Dispatcher {
            exec,
            cache: Cache::new(opts.limits),
            frame,
            opts,
            stats: Stats::default(),
            why: Vec::new(),
            code_bits: R::CodeBits::made(|_| 0),
            epoch: CodeEpoch::default(),
            marks: u64::MAX,
            recs: alloc::vec![Rec::EMPTY; RECS],
            fill_handle: usize::MAX,
            whys: Vec::new(),
            cfg_ok: None,
            sides: FxMap::default(),
            cache_seen: u64::MAX,
            heat: alloc::vec![0; HEAT],
            warm_profile: Vec::new(),
            warm_next: 0,
            warm_go: false,
            warm_at: 0,
            filter,
            spare: Some(Box::default()),
            link_gen: 1,
            tokens: Vec::new(),
            incoming: FxMap::default(),
            exec_chains,
            exec_ways,
            end_whys: FxMap::default(),
            useless: FxMap::default(),
            exec_away,
            soon: caps.answers_soon,
            jobs: FxMap::default(),
            making: FxMap::default(),
            next_job: 0,
            back: Vec::new(),
            filled: Vec::new(),
            cross_limit: 0,
            followed: FxMap::default(),
            census: Box::default(),
            first_seq: 0,
            recorder: None,
            decoder: None,
            pending: alloc::collections::VecDeque::new(),
            pending_at: FxMap::default(),
            reasons: ngfxe_xlat::wire::Reasons::default(),
            private: None,
            watched: Vec::new(),
        }
    }

    /// **A run apart** starts (`on`) or ends ([`ngfxe_cpu_c55x::xlat::Blocks::private_run`]): in one, the blocks' write
    /// guards mind [`SAVE`] (the frame's `wextra`), so a block writes only into a granule the run's bus has saved, which
    /// `Dispatcher::take_saved` clears the bit of; at its end the bit holds again on each, and the guards are as
    /// before. Nothing for a translator whose blocks are not made for such runs.
    pub fn private_run(&mut self, on: bool) {
        if !self.opts.front.bus.has(front::BusRules::PRIVATE_RUNS) {
            return;
        }
        if on {
            // outside a run apart every granule holds the bit: one without it would take a block's writes unsaved
            debug_assert!(
                self.frame.guest.attr.cells().iter().all(|a| a & SAVE != 0),
                "a granule without SAVE at a run apart's start"
            );
            self.frame.guest.wextra = u64::from(SAVE);
            self.private = Some(Vec::new());
        } else {
            self.frame.guest.wextra = 0;
            for g in self.private.take().unwrap_or_default() {
                if let Some(a) = self.frame.guest.attr.cells_mut().get_mut(g as usize) {
                    *a |= SAVE;
                }
            }
        }
    }

    /// In a run apart, the granules `bus` saved since it was last asked: [`SAVE`] cleared on each, so a block's writes
    /// there go on in the block. Asked before every offer's blocks run, after the interpreter's bundles that saved them.
    fn take_saved<B: C55xBus>(&mut self, bus: &mut B) {
        let (Some(cleared), attr) = (self.private.as_mut(), self.frame.guest.attr.cells_mut()) else {
            return;
        };
        bus.take_saved(&mut |g| {
            if let Some(a) = attr.get_mut(g as usize) {
                *a &= !SAVE;
                cleared.push(g);
            }
        });
    }

    /// **Watches data words** ([`ngfxe_cpu_c55x::xlat::Blocks::watch`]): their granules hold [`CODE`] as a code page's
    /// do, so the blocks' write guards leave a store there to the interpreter, and no block is made otherwise. The
    /// granules watched before keep the bit only in a code page. While words are watched, no block is dropped for leaving
    /// at its first bundle. Returns whether every word lies in the fast path's window; a block reaches the words past it
    /// through its bus's ports alone.
    pub fn watch(&mut self, words: &[(u32, u32)]) -> bool {
        let all = R::WINDOW_WORDS / GRANULE_WORDS;
        let now = words
            .iter()
            .filter(|w| w.1 != 0)
            .map(|&(lo, n)| lo / GRANULE_WORDS..lo.saturating_add(n).div_ceil(GRANULE_WORDS).min(all))
            .filter(|g| !g.is_empty());
        if !now.clone().eq(self.watched.iter().cloned()) {
            let (code, attr) = (self.code_bits.cells(), self.frame.guest.attr.cells_mut());
            for g in self.watched.drain(..).flatten() {
                let p = g as usize / PAGE_GRANULES;
                if code.get(p / 64).is_none_or(|w| w & (1 << (p % 64)) == 0)
                    && let Some(a) = attr.get_mut(g as usize)
                {
                    *a &= !CODE;
                }
            }
            self.watched.extend(now);
            self.mark_watched();
        }
        words
            .iter()
            .all(|&(lo, n)| n == 0 || lo.saturating_add(n) <= R::WINDOW_WORDS)
    }

    /// **Keeps data words from the blocks** ([`ngfxe_cpu_c55x::xlat::Blocks::hold`]): the granules of `now` are
    /// [`SLOW`], those of `was` no longer. No block is made otherwise for it: the loads of a RAM with slow pages ask
    /// ([`front::FrontOptions::slow_pages`]), and where they don't no word is kept.
    pub fn hold(&mut self, was: &[(u32, u32)], now: &[(u32, u32)]) -> bool {
        let can = self.opts.front.slow_pages && now.iter().all(|&(lo, n)| lo.saturating_add(n) <= R::RAM_WORDS);
        let attr = self.frame.guest.attr.cells_mut();
        let mut mark = |words: &[(u32, u32)], bit: u8| {
            for &(lo, n) in words.iter().filter(|w| w.1 != 0) {
                let granules = (lo / GRANULE_WORDS) as usize..(lo + n).div_ceil(GRANULE_WORDS) as usize;
                for a in attr.get_mut(granules).into_iter().flatten() {
                    *a = *a & !SLOW | bit;
                }
            }
        };
        mark(was, 0);
        if can {
            mark(now, SLOW);
        }
        can
    }

    /// Holds [`CODE`] on the granules watched.
    fn mark_watched(&mut self) {
        for g in self.watched.iter().cloned().flatten() {
            if let Some(a) = self.frame.guest.attr.cells_mut().get_mut(g as usize) {
                *a |= CODE;
            }
        }
    }

    /// The links a chain point holds in the code (1 or 2): an exit whose successor alternates between two blocks is
    /// linked to both; a third replaces the older.
    fn ways(&self) -> usize {
        self.exec_ways
    }

    /// Whether links are set in the blocks' code: the executor follows them, the dispatcher chains blocks and sets them.
    fn in_code(&self) -> bool {
        self.exec_chains && self.opts.chain && self.opts.links_in_code
    }

    /// Whether only a block's first bundle is held to the step's edge ([`DispatchOptions::edge_first`] with
    /// `front::IoMode::FirstBundle`).
    fn first_only(&self) -> bool {
        self.opts.edge_first && self.opts.front.io == front::IoMode::FirstBundle
    }

    /// Marks the data words `[lo, hi)` as [`SLOW`]: every access there is the interpreter's. Call it before any
    /// translation (earlier blocks read only their write guards' attributes).
    pub fn mark_slow(&mut self, lo: u32, hi: u32) {
        self.frame.guest.mark_words(lo, hi, SLOW);
        self.opts.front.slow_pages = true;
    }

    /// Counts a reason no block ran, most recent first (a failure mostly repeats the last reason).
    fn note(&mut self, why: &'static str) {
        let at = self.why.iter().position(|(w, _)| core::ptr::eq(*w, why));
        match at {
            Some(0) => self.why[0].1 += 1,
            Some(i) => {
                self.why[i].1 += 1;
                self.why[..=i].rotate_right(1);
            }
            None => self.why.insert(0, (why, 1)),
        }
    }

    /// The counts with the reasons sorted (most first).
    #[must_use]
    pub fn stats(&self) -> Stats {
        let mut s = self.stats.clone();
        let mut by: FxMap<&'static str, u64> = FxMap::default();
        for (w, n) in &self.why {
            *by.entry(*w).or_insert(0) += n;
        }
        s.short = self.filter.short;
        for (w, n) in [(NOT_HOT, self.filter.quick[0]), (MAKING, self.filter.quick[1])] {
            if n != 0 {
                *by.entry(w).or_insert(0) += n;
            }
        }
        s.why = by.into_iter().collect();
        s.why.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        s
    }

    /// A slot's record of a failure for `why` now.
    fn failed(&mut self, why: &'static str) -> Seen {
        let i = match self.whys.iter().position(|w| core::ptr::eq(*w, why)) {
            Some(i) => i,
            None => {
                self.whys.push(why);
                self.whys.len() - 1
            }
        };
        Seen::Failed(u16::try_from(i).unwrap_or(u16::MAX), self.epoch.writes as u32)
    }
}

/// A chain's budget and edge: in the translator's units, or as local times in master ticks (run-ahead), turned into
/// cycles once a block is found to run.
#[derive(Clone, Copy, Debug)]
enum Budget {
    Units(u64, u64),
    Ticks(u64, u64),
}

/// How a variant's run went.
enum Run {
    /// It ran `steps` bundles, `spent` of the budget, and left at `site` (of block `last` when links in the code led
    /// there, else [`Found::NONE`]); `stop` when the last link's target refused the state.
    Ran {
        steps: u64,
        spent: u64,
        site: u16,
        last: Found,
        stop: bool,
        /// The exit whose link's target refused the state, with `stop` (the dispatcher's lookup after a refusal): its
        /// block and site, or [`Found::NONE`].
        refused: Found,
        /// The new step's edge, when the run crossed the machine's step itself (`Guest::cross`).
        edge: Option<u64>,
    },
    /// Its entry checks refused the state: nothing ran.
    NotVariant,
    /// It was dropped or evicted.
    Stale,
    /// The budget is shorter than its bundles.
    NoRoom,
    /// Its executor has not got its code yet ([`Executor::ready`]): nothing ran.
    Pending,
    /// Its bytes cannot be read now without a trace on the bus ([`Ram::fetch_quiet`]): nothing ran.
    Loud,
}
