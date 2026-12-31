// SPDX-License-Identifier: MPL-2.0

//! The executor: [`ngfxe_xlat::exec::Executor`] over wasm modules generated at run time. It lowers each block
//! ([`crate::lower`]), gathers blocks into modules ([`WasmOptions::batch`]), hands each module to a [`Host`] and calls
//! a block through the core's function table.
//!
//! **While a block waits for its module** the safe executor runs it ([`Waiting::Safe`], the default: 0.77 times the
//! interpreter's speed). [`Waiting::Interpret`] declines it instead, which made five times the blocks on the FR call
//! (the translator makes a block at every bundle the interpreter stops at). Either way the results are the
//! interpreter's. A block that runs long in safe code may be compiled at once instead ([`WasmOptions::here_after`]).
//!
//! A chain point's exit carries the point, and the run calls the successor through the table where its link holds
//! ([`Lowering::chain`](crate::lower::Lowering::chain)); links within one group function are followed in its code
//! ([`WasmOptions::in_function`]), and those into another one too where asked ([`WasmOptions::through`]). A bundle whose
//! fetch misses the Lead3's instruction cache fills it through the
//! module's `fill` import and runs on (`ngfxe_xlat::ir::Inst::Fill`). Blocks may be made on a second worker
//! ([`Host::maker`], [`crate::maker`]); a making it can no longer answer comes back as [`Made::Lost`] and is made again
//! later. Hot blocks are lowered again into group functions of their own ([`WasmOptions::regroup_after`]), which go in
//! one at a time ([`WasmOptions::regroup_every`]).

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::marker::PhantomData;
use core::ops::Range;

use ngfxe_xlat::exec::abi::{chain_exit, chain_point};
use ngfxe_xlat::exec::{self as xe, Caps, Ctx, Executor, HeldLink, Job, Left, Link, LinkHead, Made, Safe};
use ngfxe_xlat::field::W;
use ngfxe_xlat::frame::STEPS;
use ngfxe_xlat::guest::{Block as _, Guest};
use ngfxe_xlat::ir::Func;
use ngfxe_xlat::wire::Wire;
use wasm_encoder::Function;

use crate::lower::{CELL_CHECKS, Cell, Frag, GroupBlock, JUMPING, Lowering, frag, lower_group, module_named};
use crate::maker::Whole;

/// JavaScriptCore's `maximumOMGCandidateCost`: a function whose code passes this many bytes never leaves its baseline
/// tier for the optimising one (WebKit's `BBQJIT` and `WasmOperations`' tier-up checks, Safari 26).
pub const JSC_OMG_LIMIT: usize = 100_000;

/// The default [`WasmOptions::group_bytes`]: under [`JSC_OMG_LIMIT`] with room for a group's own code (its `br_table`,
/// a label a block).
pub const GROUP_BYTES: u32 = 96_000;

/// The default [`WasmOptions::regroup_after`]: about 15 guest seconds of a call in JavaScriptCore, by when its hot
/// code is made.
pub const REGROUP_AFTER: u64 = 15_000_000;

/// The default [`WasmOptions::regroup_every`]: about 0.3 guest seconds of a call.
pub const REGROUP_EVERY: u64 = 250_000;

/// How many entries go by between two looks for modules finished elsewhere ([`Host::poll`]): each look is a call into
/// the host, and a page's come back only between the worker's turns.
const POLL_EVERY: u32 = 64;

/// The room a making's job is begun with: more than most take, so it seldom grows.
const JOB_BYTES: usize = 4 << 10;

/// How many runs go by between two looks for the maker's answers ([`Host::made`]), each a call into the host
/// ([`Caps::ask_every`]).
const ASK_EVERY: u32 = 16;

/// What an entry of a waiting block counts for beside the steps of its loops ([`WasmOptions::here_after`]): a
/// block's without one, and the way back to the dispatcher that ends each run of it.
const ENTRY_STEPS: u64 = 32;

/// The most blocks one module compiled here takes ([`WasmOptions::here_after`]).
const HERE_MOST: usize = 16;

/// The most bytes a block's case and a chain point's link add to a group function (`crate::lower::lower_group`).
const CASE_BYTES: usize = 24;
const LINK_BYTES: usize = 40;

/// The most bytes block `f` takes in a group function, with `links` chain points.
fn size_of_case(f: &Frag, links: usize) -> usize {
    f.len() + CASE_BYTES + LINK_BYTES * links
}

/// What a host did with a module ([`Host::submit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Submit {
    /// Compiled and instantiated: its first block's table index (the others follow), or why not.
    Done(Result<u32, &'static str>),
    /// Compiling elsewhere (a promise, another worker): the ticket [`Host::poll`] will name.
    Later(u32),
}

/// The engine a module is compiled and run by, for guest `G`'s blocks.
pub trait Host<G: Guest> {
    /// Compiles and instantiates `module` of `n` blocks and returns the table base its element segment fills (the
    /// module's `x.base`).
    ///
    /// # Errors
    /// Why the module was not compiled or instantiated (the blocks then stay with the interpreter).
    fn instantiate(&mut self, module: &[u8], n: u32) -> Result<u32, &'static str>;

    /// Hands `module` over to be compiled: done now ([`Host::instantiate`], the default) or later.
    fn submit(&mut self, module: Vec<u8>, n: u32) -> Submit {
        Submit::Done(self.instantiate(&module, n))
    }

    /// A module handed over earlier that is now instantiated: its ticket and base (or why not); `None` while none is.
    fn poll(&mut self) -> Option<(u32, Result<u32, &'static str>)> {
        None
    }

    /// No block of the function at table index `index` is entered again: it may leave the table. Nothing by default.
    fn release(&mut self, index: u32) {
        let _ = index;
    }

    /// Runs block `entry` of the function at table index `index` over `ctx`. Returns its exit site, a chain point
    /// above its 16 bits ([`ngfxe_xlat::exec::abi::chain_exit`]), and above bit 32 the slot of the block that left plus
    /// one (links followed in the function's code may have moved the run on).
    fn call(&mut self, index: u32, entry: u32, ctx: &mut Ctx<'_, G>) -> i64;

    /// Whether the engine has WebAssembly's tail calls, by which a function's code follows links
    /// ([`WasmOptions::in_function`]): an engine without them refuses every module that has one. True by default.
    fn tail_calls(&self) -> bool {
        true
    }

    /// Whether the host's modules may import the jump into another function ([`crate::lower::JUMP_FUNC`]), which
    /// [`WasmOptions::through`] takes. False by default.
    fn jumps(&self) -> bool {
        false
    }

    /// Seconds by the host's clock (the statistics' times; 0 without one).
    fn now(&self) -> f64 {
        0.0
    }

    /// Whether a worker beside this one makes blocks ([`crate::maker`]). None by default.
    fn maker(&self) -> bool {
        false
    }

    /// Whether a making on the second worker may ask for a further round ([`Caps::rounds_away`]). False by default: the
    /// core's worker takes answers only between slices, so a round costs a slice.
    fn maker_rounds(&self) -> bool {
        false
    }

    /// Whether the second worker's answers can be taken within a slice ([`Caps::answers_soon`]). True by default.
    fn maker_soon(&self) -> bool {
        true
    }

    /// The host's count of a warm start's makings ahead of their first meeting ([`Caps::warm_ahead`]); `None` by
    /// default (the dispatcher's option).
    fn maker_warm_ahead(&self) -> Option<u32> {
        None
    }

    /// Hands making `id`'s job ([`crate::maker::job`]) to the maker: whether it took it. Refused by default.
    fn make(&mut self, id: u64, job: Vec<u8>) -> bool {
        let _ = (id, job);
        false
    }

    /// A making's id and answer ([`crate::maker::Maker::make`]; empty where its worker stopped); `None` while none is
    /// back.
    fn made(&mut self) -> Option<(u64, Vec<u8>)> {
        None
    }
}

/// What a block waiting for its module does when entered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Waiting {
    /// Declined: the interpreter runs its bundles ([`Executor::ready`] false).
    Interpret,
    /// Run by the safe executor.
    #[default]
    Safe,
}

/// How the executor works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WasmOptions {
    /// Blocks a module holds: a batch is compiled when this many wait (1: a module a block, at once).
    pub batch: u32,
    /// A waiting block entered this many times has its batch compiled however small (0: only full batches and
    /// [`WasmExec::flush`]).
    pub flush_after: u32,
    /// What a waiting block does when entered.
    pub waiting: Waiting,
    /// With [`Waiting::Safe`]: each time the waiting blocks' safe code has run this many of the guest's steps ([`STEPS`]),
    /// those that ran most of it are compiled at once, `HERE_MOST` at most, and move in with their batches when those
    /// are back. A module compiled elsewhere is taken in between the worker's turns only, so in a long turn the blocks
    /// just made would run their safe code to its end. The steps between two such modules hold the time they take of the
    /// worker's to a share of what the safe code took. 0: never.
    pub here_after: u32,
    /// How blocks are lowered.
    pub lowering: Lowering,
    /// The most bytes of code in a group function (under [`JSC_OMG_LIMIT`]); 0: a function a block. The engines count
    /// calls toward their optimising tier per function, so a group's blocks share one count.
    pub group_bytes: u32,
    /// A diagnostic: a name section in each module (`x<n>`, functions `m<n>s<slot>k<blocks>`) for engines' profilers.
    pub names: bool,
    /// Links between blocks of one function followed in its code, reading each link's [`Cell`] (no call and no return
    /// to the run); a batch's blocks are grouped by the links among them. With
    /// [`Lowering::chain`](crate::lower::Lowering::chain), and off where the engine has no tail calls
    /// ([`Host::tail_calls`]): the executor's run follows every link then.
    pub in_function: bool,
    /// The links into other functions followed in the code too ([`Cell::func`]), by a tail call through the core's table
    /// ([`crate::lower::jumper`]): the run then follows only those a cell can't hold. With
    /// [`WasmOptions::in_function`], and where the host has the jump ([`Host::jumps`]); else as without it. Hot blocks
    /// are then not placed together again ([`WasmOptions::regroup_after`]): the run, which counts the entries, no longer
    /// sees most of them, and a link costs much the same wherever its successor is.
    pub through: bool,
    /// How many of a warm start's makings may be in flight ahead of their first meeting (`Caps::warm_ahead`), unless
    /// the host names a count ([`Host::maker_warm_ahead`]). `Some(0)`: none (they would queue before the run's own);
    /// `None`: the dispatcher's option.
    pub warm_ahead: Option<u32>,
    /// Hot blocks placed together again (with [`WasmOptions::in_function`]): after this many block entries, the blocks
    /// holding [`WasmOptions::regroup_share`] of them go into new group functions, a chain's blocks together. A batch
    /// mixes hot and cold blocks, so this keeps hot code dense. Again after four times as many entries, up to
    /// [`WasmOptions::regroup_rounds`] placements. 0: never (lowered code is then not kept).
    pub regroup_after: u64,
    /// The block entries between two functions of a placement ([`WasmOptions::regroup_after`]), each function a module
    /// of its own. An engine compiles a function at its first entry, on the thread that runs the machine, so a whole
    /// placement at once holds the machine up for half a second. 0: at once, in one module.
    pub regroup_every: u64,
    /// The share of the entries counted the blocks placed again hold, per mille ([`WasmOptions::regroup_after`]).
    pub regroup_share: u32,
    /// How many placements ([`WasmOptions::regroup_after`]).
    pub regroup_rounds: u32,
    /// The links there is room for from the start. Their tables are the executor's largest, and one that grows is copied
    /// to a new place, which a page's memory keeps when it is let go: a host that makes executors one after the other
    /// ([`ngfxe_xlat::exec::Counted`]) gives each the same room, and each finds the last one's. 0: they grow.
    pub links: u32,
}

impl Default for WasmOptions {
    fn default() -> WasmOptions {
        // modules of 64, blocks grouped under JavaScriptCore's limit: measured faster than a function a block in
        // modules of 16, in JavaScriptCore and V8
        WasmOptions {
            batch: 64,
            flush_after: 16,
            waiting: Waiting::Safe,
            here_after: 0,
            lowering: Lowering::default(),
            group_bytes: GROUP_BYTES,
            names: false,
            in_function: true,
            through: false,
            warm_ahead: Some(0),
            regroup_after: REGROUP_AFTER,
            regroup_every: REGROUP_EVERY,
            regroup_share: 990,
            regroup_rounds: 1,
            links: 0,
        }
    }
}

/// **A compiled block's code**: its slot in the executor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Code(u32);

/// Where a module's block lands: its slot, its function's index in the module, its entry in that function.
type Place = (u32, u32, u32);

/// A block's state.
enum Slot {
    /// Waiting for its module: its safe code, its IR (until first entered, or as long as it may be compiled here), its
    /// entries and the steps its safe code ran.
    Waiting {
        safe: Option<xe::Code>,
        ir: Option<Ir>,
        entries: u32,
        ran: u32,
    },
    /// In the table: the function's index, the block's entry in it.
    Ready(u32, u32),
    /// Its module failed: the interpreter (or its safe code) runs it.
    Failed(Option<xe::Code>),
}

/// The module of `bodies` (named when `names` says), with the first `optional` optional imports
/// (`lower::optional_imports`: its functions lowered that many places on).
fn assemble(bodies: &[Function], names: Option<(&str, &[alloc::string::String])>, optional: u32) -> Vec<u8> {
    if optional == 0 {
        return module_named(bodies, names);
    }
    crate::lower::module_with(bodies, names, optional)
}

/// A waiting block's IR.
enum Ir {
    /// A block's made here.
    Here(Box<Func>),
    /// In the maker's answer as it came: most blocks' is never asked for, their module in before their first entry.
    Answer(Vec<u8>, Whole),
}

impl Ir {
    /// It, read; `None` where the answer's bytes hold none (never one of this build's).
    fn read<G: Guest>(&self) -> Option<Cow<'_, Func>> {
        match self {
            Ir::Here(f) => Some(Cow::Borrowed(f)),
            Ir::Answer(bytes, at) => crate::maker::whole::<G>(bytes, *at).ok().map(Cow::Owned),
        }
    }
}

/// A link's checks as a cell holds them ([`Cell::checks`]), when a group function's code can make them: at most
/// [`CELL_CHECKS`] (a link may make more, which the executor's run then follows), each on a mask within its register's
/// width, whose four bytes from its offset (a wide register's upper half: from four on) lie in the register file.
fn cell_checks<G: Guest>(h: &HeldLink) -> Option<[[u32; 4]; CELL_CHECKS]> {
    // a link that checks the instruction cache's blocks, a tripwire's age as the run made it, or the step's edge (into
    // a block that reaches the I/O space): the executor's run follows it -- the group function's link routine, on every
    // hop in a function, makes none of these
    if usize::from(h.n) > CELL_CHECKS
        || h.nf != 0
        || h.edge_need != 0
        || h.checks[..usize::from(h.n)]
            .iter()
            .any(|c| G::age_index(c.field).is_some())
    {
        return None;
    }
    let mut out = [[0u32; 4]; CELL_CHECKS];
    for (o, c) in out.iter_mut().zip(&h.checks[..usize::from(h.n)]) {
        let i = G::info(c.field);
        let bits = i.w.bits();
        if c.high && i.w != W::B64 {
            return None;
        }
        let off = i.offset + if c.high { 4 } else { 0 };
        if i.frame || (bits < 32 && u64::from(c.mask) >> bits != 0) || off + 4 > size_of::<G::Regs>() {
            return None;
        }
        *o = [off as u32, c.mask, c.value, u32::from(c.ne)];
    }
    Some(out)
}

/// Blocks of these `sizes` (in bytes of code) divided into functions: consecutive blocks while they fit `cap` bytes, a
/// block over it alone; 0: each block alone.
fn functions_of(sizes: &[usize], cap: usize) -> Vec<Range<usize>> {
    let mut groups: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    let mut size = 0;
    for (i, &b) in sizes.iter().enumerate() {
        if i > start && (cap == 0 || size + b > cap) {
            groups.push(start..i);
            start = i;
            size = 0;
        }
        size += b;
    }
    if start < sizes.len() {
        groups.push(start..sizes.len());
    }
    groups
}

/// What the executor did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Blocks lowered.
    pub blocks: u64,
    /// Modules handed to the host.
    pub modules: u64,
    /// Functions in them (a block each, or groups).
    pub functions: u64,
    /// Their bytes.
    pub bytes: u64,
    /// Modules that failed (their blocks left to the interpreter).
    pub failed: u64,
    /// Seconds lowering and encoding (the host's clock).
    pub lower_s: f64,
    /// Seconds in the host's compile and instantiation, as this executor waited for them.
    pub compile_s: f64,
    /// Entries of waiting blocks: declined, or run by the safe executor.
    pub waited: u64,
    /// The largest function, in blocks.
    pub largest: u32,
    /// Blocks whose code alone passes JavaScriptCore's optimising tier's size limit ([`JSC_OMG_LIMIT`]).
    pub oversize: u64,
    /// Links written into their cells for a function's code to follow (the successor in the same function).
    pub in_function: u64,
    /// Links written into their cells whose successor is in another function ([`WasmOptions::through`]).
    pub through: u64,
    /// Links set that a function's code cannot follow (the successor in another function, or checks of another form).
    pub across: u64,
    /// Links the executor's run followed between its calls (those across functions, or that a function's code could
    /// not follow).
    pub run_hops: u64,
    /// Blocks the executor's run went on to from the dispatcher's entry records (the run loop's lookup).
    pub lookups: u64,
    /// Makings handed to the maker on the second worker.
    pub jobs: u64,
    /// Their jobs' bytes.
    pub job_bytes: u64,
    /// Answers taken back with a block (lowered there).
    pub away_blocks: u64,
    /// Answers taken back with a failure or a further round.
    pub away_other: u64,
    /// Makings lost (the maker gone), made again later.
    pub away_lost: u64,
    /// The answers' bytes.
    pub answer_bytes: u64,
    /// Seconds encoding the jobs and reading the answers here (the host's clock).
    pub wire_s: f64,
    /// Waiting blocks whose safe code was made at their first entry (`WasmExec::make_safe`).
    pub lazy_safe: u64,
    /// The steps safe code ran, an entry counted as `ENTRY_STEPS` beside its loops'.
    pub stood_in: u64,
    /// Waiting blocks compiled here ([`WasmOptions::here_after`]).
    pub here: u64,
    /// The modules that took.
    pub here_modules: u64,
    /// Blocks of [`Stats::here`] lowered for it again, their code not kept.
    pub here_again: u64,
    /// The hot blocks' placements ([`WasmOptions::regroup_after`]).
    pub regroups: u64,
    /// The blocks they placed.
    pub regrouped: u64,
    /// The functions they made.
    pub regroup_functions: u64,
    /// Their modules' bytes.
    pub regroup_bytes: u64,
    /// The links between the blocks placed that their functions' code follows.
    pub regroup_links: u64,
    /// The links among the blocks the placements chose, and those of them a function's code can follow
    /// ([`Cell`]'s form).
    pub regroup_among: u64,
    /// See [`Stats::regroup_among`].
    pub regroup_formable: u64,
}

/// The wasm executor of guest `G`'s blocks over host `H`.
pub struct WasmExec<G: Guest, H: Host<G>> {
    /// The host.
    pub host: H,
    /// The options.
    pub opts: WasmOptions,
    /// The counts.
    pub stats: Stats,
    slots: Vec<Slot>,
    /// The blocks waiting for a module.
    queue: Vec<Queued>,
    /// Modules compiling elsewhere: their tickets, their blocks' places, and whether they place hot blocks again.
    later: Vec<(u32, Vec<Place>, bool)>,
    /// The blocks compiled here while their batch is away ([`WasmOptions::here_after`]), each where it is still: their
    /// slots and functions.
    alone: Vec<(u32, u32)>,
    /// The steps the waiting blocks' safe code ran since the last module compiled here.
    stood: u64,
    safe: Safe,
    /// Where each block's links are in the two tables after it.
    spans: Vec<Span>,
    /// The blocks' links (with [`Lowering::chain`](crate::lower::Lowering::chain)), [`WasmExec::ways`] a chain point
    /// (generation 0: none set), each naming its successor's slot ([`HeldLink::to`]).
    links: Vec<HeldLink>,
    /// Their heads ([`LinkHead`]): all a hop of the executor's run reads of nearly every link, a chain point's ways side
    /// by side; the link itself is read only for what its head cannot hold.
    heads: Vec<LinkHead>,
    /// The chain points (block, point) whose first way leads to a block still away, their cells to be written when it is
    /// in ([`WasmOptions::through`]).
    late: Vec<(u32, u32)>,
    /// Each block's cells (with [`WasmOptions::in_function`]): one a chain point, at an address its function's code
    /// names (a boxed slice's: it never moves).
    cells: Vec<Box<[Cell]>>,
    /// Each block's variant as links into it name it (`Link::target`; 0: none yet), for the frame's `last` when a
    /// function's code followed links (a variant changes only with the links' generation).
    refs: Vec<u64>,
    /// The reasons read back from the maker's answers.
    reasons: ngfxe_xlat::wire::Reasons,
    /// Blocks made away are given whole ([`Executor::whole`]).
    whole: bool,
    /// Each block's code as lowered once and its chain points' exit sites, kept to place it again
    /// ([`WasmOptions::regroup_after`]; `None`/empty when not kept).
    kept: Vec<Option<Frag>>,
    sites: Vec<Vec<u16>>,
    /// The functions of the placement under way that are still to go in, the next one last: their blocks' slots.
    parts: Vec<Vec<u32>>,
    /// Each block's entries by the executor's run since the last placement, the entries counted in all, the count the
    /// next placement (or the next function of the one under way) waits for, and the placements made.
    heat: Vec<u32>,
    counted: u64,
    next_regroup: u64,
    regroups: u32,
    /// Whether the blocks' code is kept and their entries counted: until the last placement (then let go).
    keeping: bool,
    /// The maker's answers taken in by [`Executor::settle`] and not handed to the dispatcher yet ([`Executor::made`]).
    answers: Vec<(u64, Vec<u8>)>,
    /// The entries since the last look for finished modules ([`POLL_EVERY`]).
    unpolled: u32,
    guest: PhantomData<G>,
}

/// A block's part of the links' tables, and its budget's counter.
#[derive(Clone, Copy, Debug, Default)]
struct Span {
    /// Its first chain point's first way.
    first: u32,
    /// Its links: its chain points times the ways.
    n: u32,
    /// Its budget's counter (`Func::unit`).
    unit: u8,
}

/// A block waiting for its module: its slot, its code lowered (the maker's) or its IR to lower, its chain points' exit
/// sites.
struct Queued {
    slot: u32,
    code: Lowered,
    chains: Vec<u16>,
}

/// A waiting block's code.
enum Lowered {
    /// Its IR, lowered when its module is made.
    Ir(Func),
    /// Lowered once already (on the second worker).
    Frag(Frag),
}

/// Whether blocks go straight on into other functions in the browser of this user agent ([`WasmOptions::through`]): in
/// Chromium, where it was measured to gain, and where no browser is named (Node, the measurements'). Not in Firefox nor
/// in WebKit, which is Safari and every browser of an iPhone; Chromium's names `AppleWebKit/` too, beside `Chrome/`.
#[cfg(any(test, all(target_arch = "wasm32", target_os = "unknown")))]
pub(crate) fn jumps_in(agent: &str) -> bool {
    let chromium = agent.contains("Chrome/") || agent.contains("Chromium/");
    chromium || !(agent.contains("AppleWebKit/") || agent.contains("Firefox/"))
}

impl<G: Guest, H: Host<G>> WasmExec<G, H> {
    /// An executor over `host`.
    pub fn new(host: H, opts: WasmOptions) -> WasmExec<G, H> {
        let in_function = opts.in_function && host.tail_calls();
        let through = opts.through && in_function && opts.lowering.chain && host.jumps();
        let opts = WasmOptions {
            batch: opts.batch.max(1),
            in_function,
            through,
            regroup_after: if through { 0 } else { opts.regroup_after },
            ..opts
        };
        WasmExec {
            host,
            opts,
            stats: Stats::default(),
            slots: Vec::new(),
            queue: Vec::new(),
            later: Vec::new(),
            alone: Vec::new(),
            stood: 0,
            safe: Safe::new(),
            spans: Vec::new(),
            links: Vec::with_capacity(opts.links as usize),
            late: Vec::new(),
            heads: Vec::with_capacity(opts.links as usize),
            cells: Vec::new(),
            refs: Vec::new(),
            reasons: ngfxe_xlat::wire::Reasons::default(),
            whole: false,
            kept: Vec::new(),
            sites: Vec::new(),
            parts: Vec::new(),
            heat: Vec::new(),
            counted: 0,
            next_regroup: opts.regroup_after,
            regroups: 0,
            keeping: opts.regroup_after != 0 && opts.regroup_rounds != 0 && opts.in_function && opts.lowering.chain,
            answers: Vec::new(),
            unpolled: 0,
            guest: PhantomData,
        }
    }

    /// Whether hot blocks are still to be placed together again ([`WasmOptions::regroup_after`]): the blocks' code kept
    /// and their entries counted until the last placement.
    fn regrouping(&self) -> bool {
        self.keeping
    }

    /// Two links a chain point ([`Caps::link_ways`]; with [`Lowering::chain`](crate::lower::Lowering::chain)); a
    /// function's code follows the first alone.
    fn ways(&self) -> usize {
        2
    }

    /// Block `s`'s links, [`WasmExec::ways`] a chain point (generation 0: none set).
    fn links_of(&self, s: usize) -> &[HeldLink] {
        let span = self.spans.get(s).copied().unwrap_or_default();
        let first = span.first as usize;
        self.links.get(first..first + span.n as usize).unwrap_or(&[])
    }

    /// The slots block `s`'s links lead to.
    fn successors(&self, s: usize) -> impl Iterator<Item = usize> + '_ {
        self.links_of(s)
            .iter()
            .filter(|l| l.generation != 0)
            .map(|l| l.to as usize)
    }

    /// Whether links are followed in the functions' code.
    fn in_function(&self) -> bool {
        self.opts.in_function && self.opts.lowering.chain
    }

    /// Hands every waiting block to the host as one module (or several of [`WasmOptions::batch`] at most).
    pub fn flush(&mut self) {
        while !self.queue.is_empty() {
            let n = self.queue.len().min(self.opts.batch as usize);
            let batch: Vec<Queued> = self.queue.drain(..n).collect();
            self.submit(batch);
        }
    }

    /// Blocks waiting for a module, here or elsewhere.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.queue.len() + self.later.iter().filter(|l| !l.2).map(|l| l.1.len()).sum::<usize>()
    }

    /// Functions of the hot blocks' placement under way that are still to go in ([`WasmOptions::regroup_every`]).
    #[must_use]
    pub fn to_place(&self) -> usize {
        self.parts.len()
    }

    /// Takes in the modules the host finished elsewhere.
    pub fn poll(&mut self) {
        self.unpolled = 0;
        while !self.later.is_empty() {
            let Some((ticket, r)) = self.host.poll() else { break };
            if let Some(i) = self.later.iter().position(|l| l.0 == ticket) {
                let (_, places, moved) = self.later.swap_remove(i);
                if moved {
                    self.place_again(&places, r);
                } else {
                    self.place(&places, r);
                }
            }
        }
    }

    /// A batch's blocks in group order: blocks joined by the links set among them kept together (each set from its
    /// first block, following the links breadth-first), sets in the order the batch met them.
    fn by_links(&self, batch: &mut Vec<Queued>) {
        let n = batch.len();
        let at = |s: u32| batch.iter().position(|b| b.slot == s);
        // the links among the batch's blocks, both ways
        let mut next: Vec<Vec<usize>> = alloc::vec![Vec::new(); n];
        for (i, q) in batch.iter().enumerate() {
            for to in self.successors(q.slot as usize) {
                if let Some(j) = at(to as u32)
                    && j != i
                {
                    next[i].push(j);
                    next[j].push(i);
                }
            }
        }
        if next.iter().all(Vec::is_empty) {
            return;
        }
        let mut order: Vec<usize> = Vec::with_capacity(n);
        let mut seen = alloc::vec![false; n];
        for start in 0..n {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            let first = order.len();
            order.push(start);
            let mut k = first;
            while k < order.len() {
                let i = order[k];
                k += 1;
                for &j in &next[i] {
                    if !seen[j] {
                        seen[j] = true;
                        order.push(j);
                    }
                }
            }
        }
        let mut old: Vec<Option<Queued>> = batch.drain(..).map(Some).collect();
        batch.extend(order.into_iter().filter_map(|i| old[i].take()));
    }

    fn submit(&mut self, mut batch: Vec<Queued>) {
        let t0 = self.host.now();
        let lowering = self.opts.lowering;
        if self.in_function() {
            self.by_links(&mut batch);
        }
        let mut frags: Vec<Frag> = Vec::with_capacity(batch.len());
        let mut slots: Vec<u32> = Vec::with_capacity(batch.len());
        let mut chains: Vec<Vec<u16>> = Vec::with_capacity(batch.len());
        for q in batch {
            frags.push(match q.code {
                Lowered::Ir(f) => frag::<G>(&f, lowering),
                Lowered::Frag(f) => f,
            });
            slots.push(q.slot);
            chains.push(q.chains);
        }
        let refs: Vec<&Frag> = frags.iter().collect();
        let (bytes, places, n) = self.module_of(&slots, &refs, &chains);
        // kept to be placed again
        if self.regrouping() {
            for ((s, f), ch) in slots.iter().zip(frags).zip(chains) {
                if let Some(k) = self.kept.get_mut(*s as usize) {
                    *k = Some(f);
                }
                if let Some(c) = self.sites.get_mut(*s as usize) {
                    *c = ch;
                }
            }
        }
        self.stats.lower_s += self.host.now() - t0;
        self.stats.modules += 1;
        self.stats.functions += u64::from(n);
        self.stats.bytes += bytes.len() as u64;
        let t1 = self.host.now();
        let s = self.host.submit(bytes, n);
        self.stats.compile_s += self.host.now() - t1;
        match s {
            Submit::Done(r) => self.place(&places, r),
            Submit::Later(ticket) => self.later.push((ticket, places, false)),
        }
    }

    /// A module of the blocks `slots` in this order (code `frags`, chain points' exit sites `chains`), grouped under
    /// [`WasmOptions::group_bytes`]: its bytes, where each block lands, and its functions.
    fn module_of(&mut self, slots: &[u32], frags: &[&Frag], chains: &[Vec<u16>]) -> (Vec<u8>, Vec<Place>, u32) {
        let lowering = self.opts.lowering;
        // a module whose blocks call the coprocessor or the long far read imports those calls too, after the others:
        // its functions as many places on
        let jumps = self.opts.through;
        let optional = if jumps {
            JUMPING
        } else {
            crate::lower::optional_imports(frags)
        };
        let linked = self.in_function();
        // each block's chain points' exits and cells, for its function's code
        let cells: Vec<Vec<(i64, u32)>> = slots
            .iter()
            .zip(chains)
            .map(|(s, ch)| {
                if !linked {
                    return Vec::new();
                }
                let c = self.cells.get(*s as usize);
                ch.iter()
                    .enumerate()
                    .filter_map(|(p, site)| {
                        // on wasm32 a pointer is its offset in the core's memory
                        let at = core::ptr::from_ref(c?.get(p)?) as usize;
                        Some((chain_exit(*site, p), at as u32))
                    })
                    .collect()
            })
            .collect();
        let sizes: Vec<usize> = frags
            .iter()
            .zip(&cells)
            .map(|(f, c)| size_of_case(f, c.len()))
            .collect();
        self.stats.oversize += sizes.iter().filter(|&&b| b > JSC_OMG_LIMIT).count() as u64;
        let groups = functions_of(&sizes, self.opts.group_bytes as usize);
        let mut places: Vec<Place> = Vec::with_capacity(slots.len());
        let mut bodies: Vec<Function> = Vec::with_capacity(groups.len());
        for (g, r) in groups.iter().enumerate() {
            for (e, i) in r.clone().enumerate() {
                places.push((slots[i], g as u32, e as u32));
            }
            let blocks: Vec<GroupBlock<'_>> = r
                .clone()
                .map(|i| GroupBlock {
                    frag: frags[i],
                    slot: slots[i],
                    cells: &cells[i],
                })
                .collect();
            bodies.push(lower_group::<G>(&blocks, g as u32 + optional, lowering, jumps));
            self.stats.largest = self.stats.largest.max(r.len() as u32);
        }
        let bytes = if self.opts.names {
            let m = self.stats.modules;
            let names: Vec<alloc::string::String> = groups
                .iter()
                .map(|r| alloc::format!("m{m}s{}k{}", slots[r.start], r.len()))
                .collect();
            assemble(&bodies, Some((&alloc::format!("x{m}"), &names)), optional)
        } else {
            assemble(&bodies, None, optional)
        };
        (bytes, places, bodies.len() as u32)
    }

    /// The hot blocks placed together again ([`WasmOptions::regroup_after`]): chosen and divided into functions once,
    /// then a function placed at each turn, [`WasmOptions::regroup_every`] entries apart.
    fn regroup(&mut self) {
        if self.parts.is_empty() {
            self.choose();
        }
        if let Some(slots) = self.parts.pop() {
            self.place_function(&slots);
        }
        if !self.parts.is_empty() {
            self.next_regroup = self.counted.saturating_add(self.opts.regroup_every);
        } else if self.regroups < self.opts.regroup_rounds {
            // the next placement after four times as many entries
            let next = self
                .opts
                .regroup_after
                .saturating_mul(4u64.saturating_pow(self.regroups));
            self.next_regroup = self.counted.saturating_add(next);
        } else {
            // after the last placement the blocks' code and their counts are let go
            self.next_regroup = u64::MAX;
            self.keeping = false;
            self.kept = Vec::new();
            self.sites = Vec::new();
            self.heat = Vec::new();
        }
    }

    /// Chooses a placement's blocks by their entries since the last one, puts them in order and divides them into the
    /// functions to place (none where no block was entered).
    fn choose(&mut self) {
        self.regroups += 1;
        let t0 = self.host.now();
        let n = self.slots.len();
        let placeable = |s: usize, me: &Self| {
            matches!(me.slots.get(s), Some(Slot::Ready(..))) && me.kept.get(s).is_some_and(Option::is_some)
        };
        let heat = |s: usize, me: &Self| me.heat.get(s).copied().unwrap_or(0);
        let mut by_heat: Vec<usize> = (0..n).filter(|&s| heat(s, self) > 0 && placeable(s, self)).collect();
        by_heat.sort_by_key(|&s| (core::cmp::Reverse(heat(s, self)), s));
        let total: u64 = by_heat.iter().map(|&s| u64::from(heat(s, self))).sum();
        let want = total.saturating_mul(u64::from(self.opts.regroup_share.min(1000))) / 1000;
        let mut hot = alloc::vec![false; n];
        let mut acc = 0u64;
        let mut seeds: Vec<usize> = Vec::new();
        for &s in &by_heat {
            if acc >= want {
                break;
            }
            hot[s] = true;
            seeds.push(s);
            acc += u64::from(heat(s, self));
        }
        // the blocks a hot block's links in a function's code lead to: entered there, not counted
        let ways = self.ways();
        let mut stack = seeds.clone();
        while let Some(s) = stack.pop() {
            for (p, cell) in self.cells.get(s).into_iter().flatten().enumerate() {
                if cell.generation == 0 {
                    continue;
                }
                if let Some(l) = self.links_of(s).get(p * ways).filter(|l| l.generation != 0) {
                    let to = l.to as usize;
                    if to < n && !hot[to] && placeable(to, self) {
                        hot[to] = true;
                        stack.push(to);
                    }
                }
            }
        }
        // the order: from the hottest not placed yet, the blocks its links join, breadth-first, both ways
        let mut next: Vec<Vec<usize>> = alloc::vec![Vec::new(); n];
        for s in (0..n).filter(|&s| hot[s]) {
            for to in self.successors(s) {
                if to < n && hot[to] && to != s {
                    next[s].push(to);
                    next[to].push(s);
                }
            }
        }
        let mut order: Vec<usize> = Vec::new();
        let mut seen = alloc::vec![false; n];
        let starts: Vec<usize> = seeds.iter().copied().chain((0..n).filter(|&s| hot[s])).collect();
        for st in starts {
            if seen[st] {
                continue;
            }
            seen[st] = true;
            let first = order.len();
            order.push(st);
            let mut k = first;
            while k < order.len() {
                let i = order[k];
                k += 1;
                for &j in &next[i] {
                    if !seen[j] {
                        seen[j] = true;
                        order.push(j);
                    }
                }
            }
        }
        for h in &mut self.heat {
            *h = 0;
        }
        if order.is_empty() {
            return;
        }
        for &s in &order {
            let (mut among, mut formable) = (0, 0);
            for l in self.links_of(s).iter().step_by(ways).filter(|l| l.generation != 0) {
                if hot.get(l.to as usize).copied().unwrap_or(false) {
                    among += 1;
                    formable += u64::from(cell_checks::<G>(l).is_some());
                }
            }
            self.stats.regroup_among += among;
            self.stats.regroup_formable += formable;
        }
        self.stats.regroups += 1;
        self.stats.regrouped += order.len() as u64;
        let slots: Vec<u32> = order.iter().map(|&s| s as u32).collect();
        self.parts = if self.opts.regroup_every == 0 {
            alloc::vec![slots]
        } else {
            let sizes: Vec<usize> = order
                .iter()
                .map(|&s| {
                    let links = self.cells.get(s).map_or(0, |c| c.len());
                    self.kept
                        .get(s)
                        .and_then(Option::as_ref)
                        .map_or(0, |f| size_of_case(f, links))
                })
                .collect();
            functions_of(&sizes, self.opts.group_bytes as usize)
                .into_iter()
                .rev()
                .map(|r| slots[r].to_vec())
                .collect()
        };
        self.stats.lower_s += self.host.now() - t0;
    }

    /// Places the blocks `slots` of a placement together in a module of their own, from their code kept.
    fn place_function(&mut self, slots: &[u32]) {
        let t0 = self.host.now();
        let kept = core::mem::take(&mut self.kept);
        let sites = core::mem::take(&mut self.sites);
        let frags: Vec<&Frag> = slots.iter().filter_map(|&s| kept[s as usize].as_ref()).collect();
        let chains: Vec<Vec<u16>> = slots.iter().map(|&s| sites[s as usize].clone()).collect();
        let (bytes, places, nf) = self.module_of(slots, &frags, &chains);
        drop(frags);
        self.kept = kept;
        self.sites = sites;
        self.stats.regroup_functions += u64::from(nf);
        self.stats.regroup_bytes += bytes.len() as u64;
        self.stats.lower_s += self.host.now() - t0;
        let t1 = self.host.now();
        let r = self.host.submit(bytes, nf);
        self.stats.compile_s += self.host.now() - t1;
        match r {
            Submit::Done(r) => self.place_again(&places, r),
            Submit::Later(ticket) => self.later.push((ticket, places, true)),
        }
    }

    /// Moves a placement's blocks ([`WasmExec::regroup`]) to their new table indices unless its module failed, then
    /// writes the cells of the links from them and to them again: a block's cells name its successors' cases in the
    /// function it is in now, so no link may lead to its code in the function it left. One compiled here
    /// ([`WasmExec::compile_here`]) leaves its own for good, and stays when its batch is back.
    fn place_again(&mut self, places: &[Place], r: Result<u32, &'static str>) {
        let Ok(base) = r else {
            self.stats.failed += 1;
            return;
        };
        let mut moved = alloc::vec![false; self.slots.len()];
        for &(s, func, entry) in places {
            if let Some(slot @ Slot::Ready(..)) = self.slots.get_mut(s as usize) {
                *slot = Slot::Ready(base + func, entry);
                moved[s as usize] = true;
                self.leaves_own(s);
            }
        }
        let ways = self.ways();
        let (a, b) = (self.stats.in_function, self.stats.across);
        for s in 0..self.slots.len() {
            if !matches!(self.slots[s], Slot::Ready(..)) {
                continue;
            }
            for p in 0..self.links_of(s).len() / ways {
                let l = &self.links_of(s)[p * ways];
                if moved[s] || (l.generation != 0 && moved.get(l.to as usize).copied().unwrap_or(false)) {
                    self.write_cell(s, p);
                }
            }
        }
        self.stats.regroup_links += self.stats.in_function - a;
        (self.stats.in_function, self.stats.across) = (a, b);
    }

    /// Places a module's blocks at their table indices (`base` + the function's index) and entries, or marks them
    /// failed; their cells are written again (a successor may now share their function). A block compiled here meanwhile
    /// ([`WasmExec::compile_here`]) moves in with them, but not one that hot blocks' placement has moved since
    /// ([`WasmExec::place_again`]): links in its function's code lead to it there.
    fn place(&mut self, places: &[Place], r: Result<u32, &'static str>) {
        if r.is_err() {
            self.stats.failed += 1;
        }
        let (mut left, mut moved) = (Vec::new(), false);
        for &(s, func, entry) in places {
            let here = self.alone.iter().any(|a| a.0 == s);
            let Some(slot) = self.slots.get_mut(s as usize) else {
                continue;
            };
            if matches!(slot, Slot::Ready(..)) && (r.is_err() || !here) {
                continue;
            }
            *slot = match r {
                Ok(base) => Slot::Ready(base + func, entry),
                Err(_) => Slot::Failed(match core::mem::replace(slot, Slot::Ready(0, 0)) {
                    Slot::Waiting { safe: Some(c), .. } => Some(c),
                    // its safe code not made yet (`WasmExec::make_safe`): made now, the interpreter's stand-in from here
                    Slot::Waiting { ir: Some(f), .. } => {
                        f.read::<G>().map(|f| Executor::<G>::compile(&mut self.safe, &f))
                    }
                    Slot::Waiting { .. } | Slot::Ready(..) => None,
                    Slot::Failed(safe) => safe,
                }),
            };
            left.extend(self.leaves_own(s));
            moved |= here;
        }
        if r.is_ok() && self.in_function() {
            // and of those they leave behind in a function made here: no link may lead to their code there
            let behind = self.alone.iter().filter(|a| left.contains(&a.1)).map(|a| a.0);
            for s in places.iter().map(|p| p.0).chain(behind).collect::<Vec<_>>() {
                for p in 0..self.links_of(s as usize).len() / self.ways() {
                    self.write_cell(s as usize, p);
                }
            }
        }
        if moved && self.opts.through {
            self.write_cells_to(places);
        }
        for (s, p) in core::mem::take(&mut self.late) {
            if !self.is_late(s, p) {
                self.write_cell(s as usize, p as usize);
            }
        }
    }

    /// Whether block `s`'s chain point `p` leads to a block still away: then kept for [`WasmExec::place`] to write its
    /// cell when that is in ([`WasmOptions::through`]).
    fn is_late(&mut self, s: u32, p: u32) -> bool {
        let link = self.links_of(s as usize).get(p as usize * self.ways());
        let to = link
            .filter(|l| l.generation != 0)
            .and_then(|l| self.slots.get(l.to as usize));
        let late = matches!(to, Some(Slot::Waiting { .. }));
        if late && !self.late.contains(&(s, p)) {
            self.late.push((s, p));
        }
        late
    }

    /// The cells of every link that leads to a block of `places`, written again: they name its function and its case, and
    /// none may name those it was in before ([`WasmExec::compile_here`]).
    fn write_cells_to(&mut self, places: &[Place]) {
        let mut placed = alloc::vec![false; self.slots.len()];
        for p in places {
            if let Some(x) = placed.get_mut(p.0 as usize) {
                *x = true;
            }
        }
        let ways = self.ways();
        for s in 0..self.slots.len() {
            for p in 0..self.links_of(s).len() / ways {
                let l = &self.links_of(s)[p * ways];
                if l.generation != 0 && placed.get(l.to as usize).copied().unwrap_or(false) {
                    self.write_cell(s, p);
                }
            }
        }
    }

    /// The cell of block `i`'s chain point `p`: followed in the code when the successor is in the block's function (with
    /// [`WasmOptions::through`], in any) and its checks fit a cell, else a generation of 0.
    fn write_cell(&mut self, i: usize, p: usize) {
        let through = self.opts.through;
        // the successor's function (0: the block's own) and its case there
        let place = |a: Option<&Slot>, b: Option<&Slot>| match (a, b) {
            (Some(Slot::Ready(fa, _)), Some(&Slot::Ready(fb, case))) if *fa == fb => Some((0, case)),
            (Some(Slot::Ready(..)), Some(&Slot::Ready(fb, case))) if through => Some((fb, case)),
            _ => None,
        };
        let held = self.links_of(i).get(p * self.ways()).filter(|l| l.generation != 0);
        let unit = self.spans.get(i).map_or(0, |s| s.unit);
        let new = held.and_then(|h| {
            let (func, case) = place(self.slots.get(i), self.slots.get(h.to as usize))?;
            let checks = cell_checks::<G>(h)?;
            Some(Cell {
                generation: h.generation,
                need: u64::from(h.need),
                link: u64::from(h.link),
                delta: h.delta.map(i64::from),
                case,
                entry: u32::from(h.entry),
                counter: G::info(G::COUNTERS[usize::from(unit)]).offset as u32,
                checks,
                func,
            })
        });
        let Some(cell) = self.cells.get_mut(i).and_then(|c| c.get_mut(p)) else {
            return;
        };
        match new {
            Some(c) => {
                *cell = c;
                if c.func == 0 {
                    self.stats.in_function += 1;
                } else {
                    self.stats.through += 1;
                }
            }
            None => {
                cell.generation = 0;
                self.stats.across += 1;
            }
        }
    }
}

impl<G: Guest, H: Host<G>> WasmExec<G, H> {
    /// Makes a waiting block's safe code at its first entry. Most blocks are never entered before their module is in,
    /// so this saves the core's worker making it for each.
    fn make_safe(&mut self, i: usize) {
        let Some(Slot::Waiting { safe, ir, .. }) = self.slots.get_mut(i) else {
            return;
        };
        if safe.is_some() {
            return;
        }
        let t0 = self.host.now();
        let Some(f) = ir.as_ref().and_then(Ir::read::<G>) else {
            return;
        };
        *safe = Some(Executor::<G>::compile(&mut self.safe, &f));
        drop(f);
        if self.opts.here_after == 0 {
            *ir = None;
        }
        self.stats.lower_s += self.host.now() - t0;
        self.stats.lazy_safe += 1;
    }

    /// The run loop's lookup over the dispatcher's entry records ([`ngfxe_xlat::exec::Lookup`]): a block in the table,
    /// with its function and its entry there.
    #[inline]
    fn look(&mut self, left: Left, site: u16, ctx: &mut Ctx<'_, G>) -> Option<(usize, u32, u32)> {
        let slots = &self.slots;
        let h = ctx.lookup?.next(left, site, ctx.regs, ctx.frame, &mut |h| {
            matches!(
                h.checked_sub(1).and_then(|s| slots.get(usize::try_from(s).ok()?)),
                Some(Slot::Ready(..))
            )
        })?;
        let to = usize::try_from(h - 1).unwrap_or(usize::MAX);
        let Some(&Slot::Ready(index, entry)) = self.slots.get(to) else {
            unreachable!("a block the lookup found ready is in the table")
        };
        self.stats.lookups += 1;
        Some((to, index, entry))
    }

    /// Notes a run of block `i`'s safe code, `steps` of it in loops.
    fn stood_in(&mut self, i: usize, steps: u64) {
        let steps = steps.saturating_add(ENTRY_STEPS);
        self.stats.stood_in += steps;
        if let Some(Slot::Waiting { ran, .. }) = self.slots.get_mut(i) {
            self.stood += steps;
            *ran = ran.saturating_add(u32::try_from(steps).unwrap_or(u32::MAX));
        }
    }

    /// Compiles waiting block `s` here ([`WasmOptions::here_after`]), and with it the others away whose safe code ran an
    /// eighth of that count, the longest first: a module costs about the same for one as for some. Their batches are made
    /// all the same: the blocks go there when they are back ([`WasmExec::place`]).
    fn compile_here(&mut self, s: u32) {
        if self.queue.iter().any(|q| q.slot == s) {
            self.flush();
        }
        let t0 = self.host.now();
        self.stood = 0;
        let ran = |s: u32| match self.slots.get(s as usize) {
            Some(Slot::Waiting { ir: Some(f), ran, .. }) => Some((*ran, s, f)),
            _ => None,
        };
        // a host that compiles at once has placed it by now
        let Some(first) = ran(s) else { return };
        let away = self.later.iter().flat_map(|b| &b.1).filter(|p| p.0 != s);
        let mut others: Vec<_> = away.filter_map(|p| ran(p.0)).collect();
        others.retain(|o| o.0 >= self.opts.here_after / 8);
        others.sort_unstable_by_key(|o| (core::cmp::Reverse(o.0), o.1));
        // each block's code as lowered for its batch, or lowered again where that is not kept
        let (mut slots, mut again) = (Vec::new(), Vec::new());
        for (_, s, f) in core::iter::once(first).chain(others).take(HERE_MOST) {
            let kept = self.kept.get(s as usize).is_some_and(Option::is_some);
            again.push(if kept {
                None
            } else {
                let Some(f) = f.read::<G>() else { continue };
                Some((frag::<G>(&f, self.opts.lowering), f.chains.clone()))
            });
            slots.push(s);
        }
        self.stats.here_again += again.iter().flatten().count() as u64;
        let (kept, sites) = (core::mem::take(&mut self.kept), core::mem::take(&mut self.sites));
        let (codes, chains): (Vec<&Frag>, Vec<Vec<u16>>) = slots
            .iter()
            .zip(&again)
            .filter_map(|(&s, a)| match a {
                Some((f, ch)) => Some((f, ch.clone())),
                None => Some((kept[s as usize].as_ref()?, sites[s as usize].clone())),
            })
            .unzip();
        let (bytes, places, n) = self.module_of(&slots, &codes, &chains);
        drop(codes);
        self.kept = kept;
        self.sites = sites;
        let t1 = self.host.now();
        let r = self.host.instantiate(&bytes, n);
        self.stats.lower_s += t1 - t0;
        self.stats.compile_s += self.host.now() - t1;
        self.stats.here += slots.len() as u64;
        self.stats.here_modules += 1;
        self.place(&places, r);
        if let Ok(base) = r {
            self.alone.extend(places.iter().map(|p| (p.0, base + p.1)));
        }
    }

    /// Block `s` leaves the function it was compiled into here, if it was ([`WasmExec::compile_here`]): that function's
    /// index. The last of its blocks takes it out of the table.
    fn leaves_own(&mut self, s: u32) -> Option<u32> {
        let i = self.alone.iter().position(|a| a.0 == s)?;
        let index = self.alone.swap_remove(i).1;
        if self.alone.iter().all(|a| a.1 != index) {
            self.host.release(index);
        }
        Some(index)
    }

    /// Block `f`'s slot, waiting for its module: its code lowered `away` already (the maker's, `f` then bare and its IR
    /// in the answer) or its IR lowered when the module is made.
    fn enqueue(&mut self, f: &Func, away: Option<(Frag, Ir)>) -> Code {
        let t0 = self.host.now();
        let (lowered, answered) = away.unzip();
        // a waiting block's safe code made at its first entry (`WasmExec::make_safe`): its IR kept until then
        let ir =
            (self.opts.waiting == Waiting::Safe).then(|| answered.unwrap_or_else(|| Ir::Here(Box::new(f.clone()))));
        self.stats.lower_s += self.host.now() - t0;
        self.stats.blocks += 1;
        let h = self.slots.len() as u32;
        self.slots.push(Slot::Waiting {
            safe: None,
            ir,
            entries: 0,
            ran: 0,
        });
        let n = if self.opts.lowering.chain { f.chains.len() } else { 0 };
        let ways = n * self.ways();
        self.spans.push(Span {
            first: self.links.len() as u32,
            n: ways as u32,
            unit: f.unit,
        });
        self.links.resize(self.links.len() + ways, HeldLink::default());
        self.heads.resize(self.links.len(), LinkHead::default());
        self.cells.push(if self.in_function() {
            alloc::vec![Cell::default(); n].into_boxed_slice()
        } else {
            Box::default()
        });
        self.refs.push(0);
        if self.regrouping() {
            self.kept.push(None);
            self.sites.push(Vec::new());
            self.heat.push(0);
        }
        self.queue.push(Queued {
            slot: h,
            code: match lowered {
                Some(fr) => Lowered::Frag(fr),
                None => Lowered::Ir(f.clone()),
            },
            chains: f.chains.clone(),
        });
        if self.queue.len() >= self.opts.batch as usize {
            self.flush();
        }
        Code(h)
    }
}

impl<G: Wire, H: Host<G>> Executor<G> for WasmExec<G, H> {
    type Code = Code;

    /// Resume points always (the lowering's segmented body), two links a chain point, and makings on the second worker
    /// when the host has one ([`Host::maker_rounds`], [`Host::maker_warm_ahead`]).
    fn caps(&self) -> Caps {
        let maker = self.host.maker();
        Caps {
            resumes: true,
            chains: self.opts.lowering.chain,
            link_ways: self.ways() as u8,
            makes_away: maker,
            makes_from_copies: maker,
            rounds_away: self.host.maker_rounds(),
            answers_soon: self.host.maker_soon(),
            warm_ahead: self.host.maker_warm_ahead().or(self.opts.warm_ahead),
            ask_every: ASK_EVERY,
            ..Caps::PLAIN
        }
    }

    fn compile(&mut self, f: &Func) -> Code {
        self.enqueue(f, None)
    }

    /// Never a closure: a making goes to the maker as its copies ([`Executor::make_copied`]).
    fn make_away(&mut self, id: u64, job: Job<G::Block>) -> bool {
        let _ = (id, job);
        false
    }

    /// The making's job to the maker ([`crate::maker::job`]): the lowering, then the copies.
    fn make_copied(&mut self, id: u64, copied: &G::Copied, _: &dyn Fn() -> Made<G::Block>) -> bool {
        let t0 = self.host.now();
        let mut bytes = Vec::with_capacity(JOB_BYTES);
        crate::maker::job::<G>(self.opts.lowering, copied, &mut bytes);
        self.stats.wire_s += self.host.now() - t0;
        let n = bytes.len() as u64;
        if !self.host.make(id, bytes) {
            return false;
        }
        self.stats.jobs += 1;
        self.stats.job_bytes += n;
        true
    }

    fn whole(&mut self, on: bool) {
        self.whole = on;
    }

    /// The maker's answers: a block slotted with its code lowered there, its IR left in the answer's bytes and the block
    /// given bare, unless it is asked for whole ([`Executor::whole`]); a making lost made again later ([`Made::Lost`]).
    fn made(&mut self, out: &mut Vec<xe::MadeBack<G::Block, Code>>) {
        // those settle took in first, then the host's since, in the order they came
        let mut held = core::mem::take(&mut self.answers);
        while let Some(a) = self.host.made() {
            held.push(a);
        }
        for (id, bytes) in held {
            let t0 = self.host.now();
            self.stats.answer_bytes += bytes.len() as u64;
            let mut got = if bytes.is_empty() {
                None
            } else {
                crate::maker::answer::<G>(&bytes, &mut self.reasons).ok()
            };
            if self.whole
                && let Some((Made::Block(b, _), Some((_, at)))) = &mut got
            {
                match crate::maker::whole::<G>(&bytes, *at) {
                    Ok(f) => *b.func_mut() = f,
                    Err(_) => got = None,
                }
            }
            self.stats.wire_s += self.host.now() - t0;
            match got {
                Some((Made::Block(b, hash), lowered)) => {
                    self.stats.away_blocks += 1;
                    let code = self.enqueue(b.func(), lowered.map(|(f, at)| (f, Ir::Answer(bytes, at))));
                    out.push((id, Made::Block(b, hash), Some(code)));
                }
                Some((m, _)) => {
                    self.stats.away_other += 1;
                    out.push((id, m, None));
                }
                None => {
                    self.stats.away_lost += 1;
                    out.push((id, Made::Lost, None));
                }
            }
        }
    }

    /// The makings the maker has not answered, the blocks waiting for a module and those whose module compiles
    /// elsewhere.
    fn in_flight(&self) -> usize {
        let answered =
            self.stats.away_blocks + self.stats.away_other + self.stats.away_lost + self.answers.len() as u64;
        let makings = usize::try_from(self.stats.jobs.saturating_sub(answered)).unwrap_or(usize::MAX);
        makings + self.waiting()
    }

    /// Never waits (the maker's answers and the engine's compiles come between the worker's turns): hands every block
    /// waiting for a module to the host, takes in the modules it finished and holds the maker's answers back for
    /// [`Executor::made`].
    fn settle(&mut self, budget_us: u64) -> usize {
        let _ = budget_us;
        self.flush();
        self.poll();
        while let Some(a) = self.host.made() {
            self.answers.push(a);
        }
        self.in_flight()
    }

    fn ready(&mut self, code: &Code) -> bool {
        if !self.later.is_empty() {
            self.unpolled += 1;
            if self.unpolled >= POLL_EVERY {
                self.poll();
            }
        }
        let (flush_after, here_after) = (self.opts.flush_after, self.opts.here_after);
        let waiting = self.opts.waiting;
        match self.slots.get_mut(code.0 as usize) {
            Some(Slot::Ready(..)) => true,
            Some(Slot::Waiting { entries, ran, .. }) => {
                *entries += 1;
                self.stats.waited += 1;
                if here_after != 0 && self.stood >= u64::from(here_after) && *ran >= here_after / 8 {
                    self.compile_here(code.0);
                    if matches!(self.slots.get(code.0 as usize), Some(Slot::Ready(..))) {
                        return true;
                    }
                } else if flush_after != 0 && *entries >= flush_after && self.queue.iter().any(|q| q.slot == code.0) {
                    self.flush();
                    if matches!(self.slots.get(code.0 as usize), Some(Slot::Ready(..))) {
                        return true;
                    }
                }
                if waiting == Waiting::Safe {
                    self.make_safe(code.0 as usize);
                }
                waiting == Waiting::Safe
            }
            Some(Slot::Failed(safe)) => safe.is_some(),
            None => false,
        }
    }

    fn run(&mut self, code: &Code, ctx: &mut Ctx<'_, G>) -> u16 {
        // the hot blocks placed together again, between blocks
        if self.counted >= self.next_regroup && self.regrouping() {
            self.regroup();
        }
        let count = self.regrouping();
        match self.slots.get(code.0 as usize) {
            Some(&Slot::Ready(index, entry)) => {
                // a chain point's link, when it holds, the successor's code called next
                let (mut i, mut index, mut entry) = (code.0 as usize, index, entry);
                loop {
                    if count {
                        if let Some(h) = self.heat.get_mut(i) {
                            *h = h.saturating_add(1);
                        }
                        self.counted += 1;
                    }
                    let r = self.host.call(index, entry, ctx);
                    // the block that left (links followed in the function's code may have taken the run on), named in
                    // the frame as a link names it
                    let last = (r >> 32) as u32;
                    if last != 0 {
                        let s = (last - 1) as usize;
                        if s != i {
                            ctx.frame.head.last = self.refs.get(s).copied().unwrap_or(0);
                        }
                        i = s;
                    }
                    let (site, point) = chain_point(r);
                    if point == 0 {
                        let Some(n) = self.look(Left::Aside, site, ctx) else {
                            return site;
                        };
                        (i, index, entry) = n;
                        continue;
                    }
                    // the first of the point's links that holds, their heads read side by side
                    let ways = self.ways();
                    let span = self.spans.get(i).copied().unwrap_or_default();
                    let at = span.first as usize + (point - 1) * ways;
                    let generation = ctx.frame.head.link_gen;
                    let heads = (point * ways <= span.n as usize)
                        .then(|| self.heads.get(at..at + ways))
                        .flatten();
                    let mut next = None;
                    // the ways set at this generation (the run loop's lookup only where every one is) -- every way seen
                    // where none held, so the lookup's test is the full one
                    let mut set = heads.is_some();
                    for (k, l) in heads.into_iter().flatten().enumerate() {
                        if l.generation != generation {
                            set = false;
                            continue;
                        }
                        let to = l.to as usize;
                        let Some(&Slot::Ready(ti, te)) = self.slots.get(to) else {
                            continue;
                        };
                        // it holds -- or, past the step's edge into a block that reaches the I/O space, it holds once
                        // the step is crossed here, as the dispatcher would between runs
                        let Some(rest) = self.links.get(at + k) else { continue };
                        if !l.follows::<G>(rest, ctx.regs, ctx.frame, &mut *ctx.ports, span.unit) {
                            continue;
                        }
                        l.enter(&mut ctx.frame.head);
                        next = Some((to, ti, te));
                        break;
                    }
                    let n = match next {
                        Some(n) => {
                            self.stats.run_hops += 1;
                            n
                        }
                        // the run loop's lookup over the dispatcher's entry records: a block in the table
                        None => {
                            let left = if set { Left::Linked } else { Left::Free };
                            let Some(n) = self.look(left, site, ctx) else {
                                return site;
                            };
                            n
                        }
                    };
                    (i, index, entry) = n;
                }
            }
            Some(Slot::Waiting { safe: Some(c), .. } | Slot::Failed(Some(c))) => {
                let site = Executor::<G>::run(&mut self.safe, c, ctx);
                self.stood_in(code.0 as usize, ctx.frame.head.counter(STEPS));
                site
            }
            // entered while waiting before `ready` made its safe code (never: the dispatcher asks `ready` first) — made
            // now
            Some(Slot::Waiting { ir: Some(_), .. }) => {
                self.make_safe(code.0 as usize);
                match self.slots.get(code.0 as usize) {
                    Some(Slot::Waiting { safe: Some(c), .. }) => Executor::<G>::run(&mut self.safe, c, ctx),
                    _ => 0,
                }
            }
            // never entered: `ready` said no (the dispatcher declines a block that is not ready); site 0, "not this
            // variant", if it were
            _ => 0,
        }
    }

    /// A block's slot plus one (the run loop's lookup's handle).
    fn handle(&self, code: &Code) -> u64 {
        u64::from(code.0) + 1
    }

    /// Sets way `way` of block `code`'s chain point `point` to `link` (a waiting successor is followed once in the
    /// table); the first way's cell is written for the function's code, which follows that way alone.
    fn set_link(&mut self, code: &Code, point: usize, way: usize, link: Option<Link<'_, Code>>) {
        let ways = self.ways();
        if way >= ways {
            return;
        }
        let i = code.0 as usize;
        if let Some(l) = &link
            && let Some(r) = self.refs.get_mut(l.to.0 as usize)
        {
            *r = l.target;
        }
        let span = self.spans.get(i).copied().unwrap_or_default();
        let k = point * ways + way;
        if k >= span.n as usize {
            return;
        }
        let held = link.map_or_else(HeldLink::default, |l| HeldLink {
            to: l.to.0,
            ..HeldLink::of(&l)
        });
        let at = span.first as usize + k;
        if let (Some(h), Some(l)) = (self.heads.get_mut(at), self.links.get_mut(at)) {
            *h = LinkHead::of::<G>(&held);
            *l = held;
        }
        if way == 0 && self.in_function() {
            self.write_cell(i, point);
            if self.opts.through {
                self.is_late(code.0, point as u32);
            }
        }
    }

    /// The counts ([`Stats`]).
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let s = &self.stats;
        writeln!(
            out,
            "xlat      wasm: {} block(s) lowered into {} module(s) of {} function(s) ({} bytes, the largest {} \
             block(s)), {} failed, {} over JavaScriptCore's optimising limit; {:.3} s lowering, {:.3} s in the \
             engine's compile; {} entries while waiting ({} still waiting; {} safe stand-in(s) made at a first entry, \
             {} step(s) in them; {} block(s) compiled here meanwhile in {} module(s), {} of them lowered again); links set {} time(s) in a function's code, {} across functions; {} link(s) followed by the run, {} block(s) \
             it went on to from the entry records",
            s.blocks,
            s.modules,
            s.functions,
            s.bytes,
            s.largest,
            s.failed,
            s.oversize,
            s.lower_s,
            s.compile_s,
            s.waited,
            self.waiting(),
            s.lazy_safe,
            s.stood_in,
            s.here,
            s.here_modules,
            s.here_again,
            s.in_function,
            s.across,
            s.run_hops,
            s.lookups
        )?;
        if s.regroups != 0 {
            writeln!(
                out,
                "xlat      wasm: hot blocks placed together again: {} time(s), {} block(s) into {} \
                 function(s) ({} bytes), {} function(s) still to go in; {} link(s) in their code, of {} among these \
                 blocks ({} of the cells' form); {} entries counted by the run",
                s.regroups,
                s.regrouped,
                s.regroup_functions,
                s.regroup_bytes,
                self.to_place(),
                s.regroup_links,
                s.regroup_among,
                s.regroup_formable,
                self.counted
            )?;
        }
        if self.opts.through {
            writeln!(
                out,
                "xlat      wasm: links into other functions set {} time(s) in the code",
                s.through
            )?;
        }
        if s.jobs != 0 || self.host.maker() {
            writeln!(
                out,
                "xlat      wasm: blocks made on the second worker: {} making(s) handed over ({} \
                 bytes), {} block(s) back lowered there, {} failure(s) or further round(s), {} lost; {} bytes of \
                 answers; {:.3} s on the wire here",
                s.jobs, s.job_bytes, s.away_blocks, s.away_other, s.away_lost, s.answer_bytes, s.wire_s
            )?;
        }
        if !self.host.tail_calls() {
            writeln!(
                out,
                "xlat      wasm: no tail calls in this browser: the run follows every link"
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use ngfxe_xlat::frame::NCTR;
    use ngfxe_xlat::ir::{Bin, Inst, Val};
    use ngfxe_xlat_testkit::toy::{R, Toy};

    use super::*;

    /// A host that takes every module, at the next free indices of the table, with no engine behind it.
    #[derive(Default)]
    struct Table {
        next: u32,
        /// Each module's functions.
        modules: Vec<u32>,
        /// The functions taken out, in order.
        released: Vec<u32>,
        /// It has the jump into another function.
        jumps: bool,
        /// The bytes of the last module.
        last: Vec<u8>,
    }

    impl Host<Toy> for Table {
        fn instantiate(&mut self, module: &[u8], n: u32) -> Result<u32, &'static str> {
            let base = self.next;
            self.next += n;
            self.modules.push(n);
            self.last = module.to_vec();
            Ok(base)
        }

        fn jumps(&self) -> bool {
            self.jumps
        }

        fn release(&mut self, index: u32) {
            self.released.push(index);
        }

        fn call(&mut self, _: u32, _: u32, _: &mut Ctx<'_, Toy>) -> i64 {
            0
        }
    }

    type Exec = WasmExec<Toy, Table>;

    /// A block of two chain points, `k` setting its size.
    fn block(k: usize) -> Func {
        let mut body = vec![Inst::Bin(0, Bin::Add, Val::V(0), Val::C(1)); 1 + k % 7];
        body.push(Inst::If(Val::V(0), vec![Inst::Exit(1)], vec![]));
        body.push(Inst::Exit(2));
        Func {
            nvars: 1,
            prologue: vec![Inst::Load(0, R[0])],
            body,
            epilogue: vec![Inst::Store(R[0], Val::V(0))],
            chains: vec![1, 2],
            ..Func::default()
        }
    }

    /// An executor that is counted tells a place for each block and one for each link it may be given.
    #[test]
    fn each_block_and_each_of_its_links_takes_a_place() {
        let (mut x, places) = ngfxe_xlat::exec::Counted::new(WasmExec::new(Table::default(), WasmOptions::default()));
        assert_eq!(places.taken(), 0);
        for n in 1..=3 {
            let _ = Executor::<Toy>::compile(&mut x, &block(n));
            // two chain points of two links
            assert_eq!(places.taken() as usize, 5 * n);
        }
        let held = &x;
        assert_eq!(Executor::<Toy>::caps(held).link_ways, 2);
    }

    /// Tables with room for so many links stay where they are until as many are taken.
    #[test]
    fn tables_with_room_for_their_links_do_not_move() {
        for (room, stays) in [(64, true), (0, false)] {
            let opts = WasmOptions {
                links: room,
                ..WasmOptions::default()
            };
            let mut x = WasmExec::<Toy, _>::new(Table::default(), opts);
            let at = |x: &WasmExec<Toy, Table>| (x.links.capacity(), x.heads.capacity());
            let first = at(&x);
            // two chain points of two links
            for n in 1..=16 {
                let _ = Executor::<Toy>::compile(&mut x, &block(n));
            }
            assert_eq!(x.links.len(), 64);
            assert_eq!(at(&x) == first, stays, "{first:?}");
        }
    }

    fn link<H: Host<Toy>>(x: &mut WasmExec<Toy, H>, from: Code, point: usize, to: Code) {
        x.set_link(
            &from,
            point,
            0,
            Some(Link {
                to: &to,
                entry: 0,
                need: 1,
                delta: [0; NCTR],
                generation: 1,
                edge_need: 0,
                token: u64::from(to.0),
                target: u64::from(to.0) + 1,
                checks: &[],
                fetched: &[],
                instr: 1,
            }),
        );
    }

    /// The blocks of [`linked`].
    const BLOCKS: usize = 60;

    /// Blocks in the table, linked and entered, a quarter of them never, the placement due.
    fn linked(every: u64) -> Exec {
        linked_on(Table::default(), every)
    }

    /// [`linked`] on `host`, its modules back ([`WasmExec::poll`]) before the blocks are linked.
    fn linked_on<H: Host<Toy>>(host: H, every: u64) -> WasmExec<Toy, H> {
        let mut x = WasmExec::new(
            host,
            WasmOptions {
                batch: 7,
                group_bytes: 2_000,
                regroup_after: 1,
                regroup_every: every,
                regroup_share: 950,
                ..WasmOptions::default()
            },
        );
        let codes: Vec<Code> = (0..BLOCKS).map(|k| x.compile(&block(k))).collect();
        x.flush();
        x.poll();
        for k in 0..BLOCKS {
            link(&mut x, codes[k], 0, codes[(k * 7 + 1) % BLOCKS]);
            link(&mut x, codes[k], 1, codes[(k + 3) % BLOCKS]);
        }
        for (k, h) in x.heat.iter_mut().enumerate() {
            *h = if k % 4 == 3 { 0 } else { 1 + (k as u32 * 37) % 100 };
        }
        x.counted = 1;
        x
    }

    /// A link is in its cell when both its blocks are in one function (with [`WasmOptions::through`], in the table), at
    /// the successor's function and case there, and in none else.
    fn cells_hold<H: Host<Toy>>(x: &WasmExec<Toy, H>) {
        for s in 0..x.slots.len() {
            for (p, cell) in x.cells[s].iter().enumerate() {
                let l = &x.links_of(s)[p * x.ways()];
                let to = (l.generation != 0).then_some(l.to as usize);
                let case = match (&x.slots[s], to.map(|t| &x.slots[t])) {
                    (Slot::Ready(here, _), Some(Slot::Ready(there, case))) if here == there => Some((0, *case)),
                    (Slot::Ready(..), Some(Slot::Ready(there, case))) if x.opts.through => Some((*there, *case)),
                    _ => None,
                };
                let got = (cell.generation != 0).then_some((cell.func, cell.case));
                assert_eq!(got, case, "block {s}, chain point {p}");
            }
        }
    }

    /// Each block's function and case.
    fn places<H: Host<Toy>>(x: &WasmExec<Toy, H>) -> Vec<Option<(u32, u32)>> {
        x.slots
            .iter()
            .map(|s| match s {
                Slot::Ready(f, e) => Some((*f, *e)),
                _ => None,
            })
            .collect()
    }

    /// The placement's next turn.
    fn turn<H: Host<Toy>>(x: &mut WasmExec<Toy, H>) {
        x.counted = x.counted.max(x.next_regroup);
        x.regroup();
        cells_hold(x);
    }

    #[test]
    fn a_placement_a_function_at_a_time_ends_as_the_whole_at_once() {
        let mut whole = linked(0);
        let before = places(&whole);
        turn(&mut whole);
        assert!(!whole.regrouping(), "the whole in one turn");
        let functions = whole.stats.regroup_functions;
        assert!(functions > 3 && whole.stats.regroup_links > 3, "{:?}", whole.stats);
        assert_eq!(whole.host.modules.last(), Some(&(functions as u32)));

        let mut parts = linked(10);
        assert_eq!(places(&parts), before);
        let mut turns = 0;
        while parts.regrouping() {
            let due = parts.next_regroup;
            turn(&mut parts);
            turns += 1;
            assert_eq!(parts.host.modules.last(), Some(&1), "a function a module");
            assert!(!parts.regrouping() || parts.next_regroup == due + 10);
        }
        assert_eq!(turns, functions);
        assert_eq!(places(&parts), places(&whole));
        assert_eq!(parts.cells, whole.cells);
        assert_eq!(parts.stats.regrouped, whole.stats.regrouped);
        assert_eq!(parts.stats.regroup_links, whole.stats.regroup_links);
        assert_eq!(parts.stats.in_function, whole.stats.in_function);
    }

    #[test]
    fn blocks_made_and_linked_between_a_placements_turns_stay_whole() {
        let mut x = linked(1);
        let mut made = Vec::new();
        while x.regrouping() {
            turn(&mut x);
            let c = x.compile(&block(made.len()));
            cells_hold(&x);
            x.flush();
            link(&mut x, c, 0, Code(made.len() as u32));
            link(&mut x, Code(made.len() as u32), 1, c);
            if let Some(&last) = made.last() {
                link(&mut x, c, 1, last);
            }
            cells_hold(&x);
            made.push(c);
        }
        assert!(made.len() > 3);
        assert!(x.kept.is_empty() && x.sites.is_empty() && x.parts.is_empty());
    }

    /// The table's host compiling elsewhere ([`Submit::Later`]), as a page's maker does: a module handed over goes
    /// into the table only when [`Host::poll`] gives it back, at most `ready` of them, the last handed over first when
    /// `lifo`.
    #[derive(Default)]
    struct Away {
        table: Table,
        /// Each module handed over and not back yet: its ticket and functions.
        out: Vec<(u32, u32)>,
        tickets: u32,
        ready: usize,
        lifo: bool,
        /// How often it was asked for a finished module.
        polls: u32,
    }

    impl Away {
        /// A host whose modules come back at once until [`Away::ready`] says otherwise.
        fn new(lifo: bool) -> Self {
            Self {
                ready: usize::MAX,
                lifo,
                ..Self::default()
            }
        }
    }

    impl Host<Toy> for Away {
        fn instantiate(&mut self, m: &[u8], n: u32) -> Result<u32, &'static str> {
            self.table.instantiate(m, n)
        }

        fn submit(&mut self, _: Vec<u8>, n: u32) -> Submit {
            self.tickets += 1;
            self.out.push((self.tickets, n));
            Submit::Later(self.tickets)
        }

        fn poll(&mut self) -> Option<(u32, Result<u32, &'static str>)> {
            self.polls += 1;
            if self.ready == 0 || self.out.is_empty() {
                return None;
            }
            self.ready -= 1;
            let (ticket, n) = if self.lifo { self.out.pop()? } else { self.out.remove(0) };
            Some((ticket, self.table.instantiate(&[], n)))
        }

        fn release(&mut self, index: u32) {
            self.table.release(index);
        }

        fn jumps(&self) -> bool {
            self.table.jumps
        }

        fn call(&mut self, _: u32, _: u32, _: &mut Ctx<'_, Toy>) -> i64 {
            0
        }
    }

    /// The blocks that share a function, each with its case, whatever the function's index.
    fn together<H: Host<Toy>>(x: &WasmExec<Toy, H>) -> Vec<Vec<(usize, u32)>> {
        let mut by: alloc::collections::BTreeMap<u32, Vec<(usize, u32)>> = alloc::collections::BTreeMap::new();
        for (s, p) in places(x).into_iter().enumerate() {
            if let Some((f, e)) = p {
                by.entry(f).or_default().push((s, e));
            }
        }
        let mut v: Vec<Vec<(usize, u32)>> = by.into_values().collect();
        v.sort();
        v
    }

    #[test]
    fn a_placement_whose_modules_come_back_later_ends_as_the_whole_at_once() {
        let mut whole = linked(0);
        turn(&mut whole);
        for lifo in [false, true] {
            let mut x = linked_on(Away::new(lifo), 10);
            x.host.ready = 0;
            let mut turns = 0;
            while x.regrouping() {
                let before = places(&x);
                turn(&mut x);
                assert_eq!(places(&x), before, "nothing moves before its module is back");
                turns += 1;
                // two of every three turns' modules back, the rest at the end
                if turns % 3 == 0 {
                    x.host.ready = 2;
                    x.poll();
                    cells_hold(&x);
                }
            }
            assert!(!x.later.is_empty(), "modules still away when the last turn is taken");
            x.host.ready = usize::MAX;
            x.poll();
            cells_hold(&x);
            assert!(x.later.is_empty() && x.host.out.is_empty());
            assert_eq!(together(&x), together(&whole), "lifo {lifo}");
            if !lifo {
                assert_eq!(places(&x), places(&whole));
            }
            assert_eq!(x.cells, whole.cells, "lifo {lifo}");
            assert_eq!(x.stats.regrouped, whole.stats.regrouped);
            assert_eq!(x.stats.in_function, whole.stats.in_function);
        }
    }

    #[test]
    fn blocks_made_while_modules_are_away_wait_for_theirs_and_stay_whole() {
        for lifo in [false, true] {
            let mut x = linked_on(Away::new(lifo), 1);
            x.host.ready = 0;
            let mut made = Vec::new();
            while x.regrouping() {
                turn(&mut x);
                let c = x.compile(&block(made.len()));
                x.flush();
                assert_eq!(places(&x)[c.0 as usize], None, "its module away, the block waits");
                link(&mut x, c, 0, Code(made.len() as u32));
                link(&mut x, Code(made.len() as u32), 1, c);
                if let Some(&last) = made.last() {
                    link(&mut x, c, 1, last);
                }
                cells_hold(&x);
                if made.len() % 2 == 1 {
                    x.host.ready = 3;
                    x.poll();
                    cells_hold(&x);
                }
                made.push(c);
            }
            assert!(made.len() > 3);
            x.host.ready = usize::MAX;
            x.poll();
            cells_hold(&x);
            assert_eq!(x.waiting(), 0);
            assert!(made.iter().all(|c| places(&x)[c.0 as usize].is_some()), "lifo {lifo}");
            assert!(x.kept.is_empty() && x.sites.is_empty() && x.parts.is_empty());
        }
    }

    /// The host is asked for finished modules once in a number of entries, and a finished module still goes in while its
    /// block is entered.
    #[test]
    fn the_host_is_asked_now_and_then() {
        let mut x = WasmExec::<Toy, Away>::new(Away::new(false), WasmOptions::default());
        x.host.ready = 0;
        let c = x.compile(&block(0));
        x.flush();
        for _ in 0..10 * POLL_EVERY {
            assert!(x.ready(&c), "its safe code runs meanwhile");
        }
        assert_eq!(x.host.polls, 10);
        x.host.ready = 1;
        for _ in 0..POLL_EVERY {
            assert!(x.ready(&c));
        }
        assert!(matches!(x.slots[0], Slot::Ready(0, 0)));
    }

    /// The steps after which some of [`ring_away`]'s blocks are compiled here, and those that let a block be one.
    const LONG: u64 = 800;
    const SHORT: u64 = LONG / 8;

    /// An executor whose modules are away, compiling here after [`LONG`] steps, with `n` blocks handed over in
    /// batches of `batch` and linked in a ring.
    fn ring_away(n: usize, batch: u32, regroup_after: u64) -> (WasmExec<Toy, Away>, Vec<Code>) {
        let options = WasmOptions {
            here_after: LONG as u32,
            batch,
            regroup_after,
            regroup_every: 0,
            ..WasmOptions::default()
        };
        let mut x = WasmExec::new(Away::default(), options);
        let codes: Vec<Code> = (0..n).map(|k| x.compile(&block(k))).collect();
        for k in 0..n {
            link(&mut x, codes[k], 0, codes[(k + 1) % n]);
        }
        (x, codes)
    }

    /// Block `c`'s safe code made, and run for `steps`.
    fn runs<H: Host<Toy>>(x: &mut WasmExec<Toy, H>, c: Code, steps: u64) {
        assert!(x.ready(&c));
        x.stood_in(c.0 as usize, steps - ENTRY_STEPS);
    }

    /// When the waiting blocks' safe code has run long, those that ran most of it are compiled here, their batch handed
    /// over all the same, and they move in with that when it is back. One that ran less waits, and the next module does
    /// for as many steps again.
    #[test]
    fn waiting_blocks_that_run_long_are_compiled_here() {
        let (mut x, codes) = ring_away(4, 64, 0);
        for (c, steps) in codes.iter().zip([LONG - 2 * SHORT, SHORT, SHORT - 1]) {
            runs(&mut x, *c, steps);
        }
        assert!(codes.iter().all(|c| x.ready(c)));
        assert_eq!(places(&x), [None; 4], "they have not run long enough");
        runs(&mut x, codes[3], ENTRY_STEPS);
        assert!(x.ready(&codes[2]) && x.ready(&codes[3]));
        assert_eq!(places(&x), [None; 4], "nor one of these two much of it");
        assert!(x.ready(&codes[0]));
        assert_eq!(places(&x), [Some((0, 0)), Some((0, 1)), None, None]);
        assert_eq!(
            (x.host.out.len(), &x.host.table.modules[..]),
            (1, &[1][..]),
            "the batch is away"
        );
        assert_eq!((x.stats.here, x.stats.here_modules, x.stats.here_again), (2, 1, 2));
        assert_eq!(x.stats.stood_in, LONG + ENTRY_STEPS - 1);
        cells_hold(&x);
        runs(&mut x, codes[2], LONG - 1);
        assert!(x.ready(&codes[2]) && places(&x)[2].is_none());
        runs(&mut x, codes[3], ENTRY_STEPS);
        assert!(x.ready(&codes[2]));
        assert_eq!(places(&x)[2..], [Some((1, 0)), None]);
        x.host.ready = 1;
        x.poll();
        assert_eq!(together(&x), [[(0, 0), (1, 1), (2, 3), (3, 2)]]);
        cells_hold(&x);
        assert!(x.alone.is_empty() && x.ready(&codes[3]));
        assert_eq!(x.host.table.released, [0, 1], "the functions made here are gone");
        // after none, never
        let mut x = WasmExec::<Toy, Away>::new(Away::default(), WasmOptions::default());
        let c = x.compile(&block(0));
        x.flush();
        runs(&mut x, c, 1 << 40);
        assert!(x.ready(&c) && x.stats.here == 0);
        assert!(
            matches!(x.slots[0], Slot::Waiting { ir: None, .. }),
            "its IR is not kept for it"
        );
    }

    /// Of more than one module takes, the ones that ran longest are compiled, beside the one that is entered.
    #[test]
    fn a_module_made_here_takes_the_longest_and_no_more() {
        let n = HERE_MOST + 3;
        let (mut x, codes) = ring_away(n, 64, 0);
        x.flush();
        for (k, c) in codes.iter().enumerate() {
            runs(&mut x, *c, SHORT + (k as u64 * 7) % n as u64);
        }
        assert!(x.ready(&codes[0]));
        let mut left: Vec<u64> = (0..n)
            .filter(|&k| places(&x)[k].is_none())
            .map(|k| (k as u64 * 7) % n as u64)
            .collect();
        left.sort_unstable();
        assert_eq!((left, x.stats.here_modules), (vec![1, 2, 3], 1));
        cells_hold(&x);
    }

    /// Two compiled here together whose batches come back one after the other: the first leaves the second, and no link
    /// of either leads to the other's code in the function it left; the last takes that function along.
    #[test]
    fn blocks_compiled_here_together_leave_one_by_one() {
        for lifo in [false, true] {
            let (mut x, codes) = ring_away(2, 1, 0);
            x.host.lifo = lifo;
            assert_eq!(x.host.out.len(), 2, "a batch each");
            runs(&mut x, codes[1], SHORT);
            runs(&mut x, codes[0], LONG);
            assert!(x.ready(&codes[0]));
            assert_eq!(places(&x), [Some((0, 0)), Some((0, 1))]);
            assert!(x.cells.iter().all(|c| c[0].generation != 0), "each follows the other");
            for left in [1, 0] {
                x.host.ready = 1;
                x.poll();
                cells_hold(&x);
                assert_eq!((x.alone.len(), x.host.table.released.len()), (left, 1 - left));
            }
            let at = places(&x).into_iter().flatten().map(|p| p.0).collect::<Vec<_>>();
            assert_eq!(at, if lifo { [2, 1] } else { [1, 2] });
        }
    }

    /// With links followed into other functions, every link to a block compiled here names its new place once its batch
    /// is back, whichever block it is of.
    #[test]
    fn links_to_a_block_compiled_here_follow_it_to_its_batch() {
        for lifo in [false, true] {
            let options = WasmOptions {
                here_after: LONG as u32,
                batch: 1,
                through: true,
                ..WasmOptions::default()
            };
            let mut host = Away {
                lifo,
                ..Away::default()
            };
            (host.table.jumps, host.table.next) = (true, 100);
            let mut x = WasmExec::<Toy, _>::new(host, options);
            let codes: Vec<Code> = (0..3).map(|k| x.compile(&block(k))).collect();
            for k in 0..3 {
                link(&mut x, codes[k], 0, codes[(k + 1) % 3]);
            }
            runs(&mut x, codes[1], SHORT);
            runs(&mut x, codes[0], LONG);
            assert!(x.ready(&codes[0]));
            assert_eq!(places(&x), [Some((100, 0)), Some((100, 1)), None]);
            cells_hold(&x);
            while x.waiting() != 0 {
                x.host.ready = 1;
                x.poll();
                cells_hold(&x);
            }
            assert!(x.alone.is_empty() && x.late.is_empty());
            assert!(x.cells.iter().all(|c| c[0].generation == 1));
        }
    }

    /// Hot blocks placed together again before the batch of one compiled here is back: it stays with them, where the
    /// links in their function's code lead to it.
    #[test]
    fn a_block_compiled_here_and_placed_again_stays_when_its_batch_is_back() {
        for lifo in [false, true] {
            let (mut x, codes) = ring_away(4, 64, 1);
            x.host.lifo = lifo;
            x.flush();
            for c in &codes[..2] {
                runs(&mut x, *c, LONG);
                assert!(x.ready(c));
            }
            assert_eq!((x.stats.here, x.stats.here_again), (2, 0), "from their code as kept");
            x.heat[..2].fill(100);
            x.counted = 1;
            x.regroup();
            assert_eq!(x.host.out.len(), 2, "both are away");
            for _ in 0..2 {
                x.host.ready = 1;
                x.poll();
                cells_hold(&x);
            }
            let at = places(&x);
            assert!(at[0].is_some() && at[0].map(|p| p.0) == at[1].map(|p| p.0), "{at:?}");
            assert!(at[2].is_some() && at[2].map(|p| p.0) == at[3].map(|p| p.0), "{at:?}");
            assert_ne!(at[0].map(|p| p.0), at[2].map(|p| p.0));
            assert!(x.stats.in_function > 0 && x.alone.is_empty());
            assert_eq!(x.host.table.released.len(), 2, "each one's own function");
        }
    }

    /// A block refused here keeps its safe code until its batch is back, and one whose batch is refused stays where it
    /// was compiled.
    #[test]
    fn a_block_compiled_here_and_its_batch_fail_apart() {
        /// The host that compiles elsewhere, refusing the modules `refused` by their number.
        struct Refusing(Away, Vec<usize>);
        impl Host<Toy> for Refusing {
            fn instantiate(&mut self, m: &[u8], n: u32) -> Result<u32, &'static str> {
                let r = self.0.instantiate(m, n)?;
                let k = self.0.table.modules.len() - 1;
                (!self.1.contains(&k)).then_some(r).ok_or("refused")
            }

            fn submit(&mut self, m: Vec<u8>, n: u32) -> Submit {
                self.0.submit(m, n)
            }

            fn poll(&mut self) -> Option<(u32, Result<u32, &'static str>)> {
                self.0.out.pop().map(|(t, n)| (t, self.instantiate(&[], n)))
            }

            fn release(&mut self, index: u32) {
                self.0.table.release(index);
            }

            fn call(&mut self, _: u32, _: u32, _: &mut Ctx<'_, Toy>) -> i64 {
                0
            }
        }
        for refused in 0..3 {
            let options = WasmOptions {
                here_after: LONG as u32,
                batch: 1,
                ..WasmOptions::default()
            };
            let mut x = WasmExec::new(Refusing(Away::default(), vec![refused]), options);
            let codes = [0, 1].map(|k| x.compile(&block(k)));
            for c in codes {
                runs(&mut x, c, LONG);
            }
            assert!(codes.iter().all(|c| x.ready(c)), "they run either way");
            let failed = x.slots.iter().filter(|s| matches!(s, Slot::Failed(Some(_)))).count();
            assert_eq!(failed, if refused == 0 { 2 } else { 0 });
            x.stood_in(0, LONG);
            assert_eq!(x.stood, 0, "it waits for no module");
            x.poll();
            let first = places(&x);
            x.poll();
            // the function made here is taken out only when nobody is in it
            let (at, gone): (_, &[u32]) = match refused {
                0 => ([Some((2, 0)), Some((1, 0))], &[]),
                1 => ([Some((2, 0)), Some((0, 1))], &[]),
                _ => ([Some((0, 0)), Some((1, 0))], &[]),
            };
            assert_eq!(places(&x), at, "{refused}: {first:?}");
            assert_eq!(x.host.0.table.released, gone);
            assert_eq!((x.stats.here, x.stats.here_modules, x.stats.failed), (2, 1, 1));
        }
    }

    #[test]
    fn a_refused_module_leaves_its_blocks_where_they_were() {
        /// The table's host, refusing every module from the `n`-th on.
        struct Refusing(Table, usize);
        impl Host<Toy> for Refusing {
            fn instantiate(&mut self, m: &[u8], n: u32) -> Result<u32, &'static str> {
                if self.0.modules.len() >= self.1 {
                    return Err("refused");
                }
                self.0.instantiate(m, n)
            }

            fn call(&mut self, _: u32, _: u32, _: &mut Ctx<'_, Toy>) -> i64 {
                0
            }
        }
        let mut x = WasmExec::<Toy, Refusing>::new(
            Refusing(Table::default(), 1),
            WasmOptions {
                regroup_after: 1,
                regroup_every: 1,
                ..WasmOptions::default()
            },
        );
        x.compile(&block(0));
        x.flush();
        x.heat[0] = 1_000;
        x.counted = 1_000;
        x.regroup();
        assert!(matches!(x.slots[0], Slot::Ready(0, 0)));
        assert_eq!(x.stats.failed, 1);
        assert!(!x.regrouping());
    }

    /// Blocks each in a function of its own, their links followed into the others' in the code: the cells of the links
    /// to a block name its function as soon as it has one, those of the links to blocks still away none; a link taken
    /// back leaves its cell; the hot blocks are not placed again.
    #[test]
    fn links_into_other_functions_are_in_their_cells_as_the_blocks_come() {
        let opts = WasmOptions {
            batch: 1,
            through: true,
            ..WasmOptions::default()
        };
        let host = Table {
            next: 100,
            jumps: true,
            ..Table::default()
        };
        let mut x = WasmExec::<Toy, _>::new(host, opts);
        assert!(x.opts.through && !x.regrouping());
        let codes: Vec<Code> = (0..12).map(|k| x.compile(&block(k))).collect();
        for k in 0..12 {
            link(&mut x, codes[k], 0, codes[(k * 5 + 1) % 12]);
            link(&mut x, codes[k], 1, codes[k]);
        }
        cells_hold(&x);
        assert_eq!((x.stats.through, x.stats.in_function), (12, 12));
        x.set_link(&codes[3], 0, 0, None);
        cells_hold(&x);
        assert_eq!(x.cells[3][0].generation, 0);
    }

    /// The same with the modules back late, in an order of their own: links set to waiting blocks take effect when those
    /// are in.
    #[test]
    fn links_into_functions_still_away_wait_for_them() {
        let opts = WasmOptions {
            batch: 3,
            group_bytes: 0,
            through: true,
            ..WasmOptions::default()
        };
        let mut host = Away::default();
        host.table.jumps = true;
        host.table.next = 100;
        let mut x = WasmExec::<Toy, _>::new(host, opts);
        let codes: Vec<Code> = (0..12).map(|k| x.compile(&block(k))).collect();
        for k in 0..12 {
            link(&mut x, codes[k], 0, codes[(k * 5 + 1) % 12]);
            link(&mut x, codes[k], 1, codes[(k + 3) % 12]);
        }
        cells_hold(&x);
        assert_eq!(x.stats.through, 0);
        while x.waiting() != 0 {
            x.host.ready = 1;
            x.poll();
            cells_hold(&x);
        }
        assert!(x.cells.iter().flat_map(|c| c.iter()).all(|c| c.generation == 1));
        assert!(x.late.is_empty());
    }

    /// Asked for on a host without the jump, or without tail calls, it is as if not asked for: the same modules, the hot
    /// blocks placed again.
    #[test]
    fn a_host_without_the_jump_works_as_before() {
        let made = |jumps: bool, through: bool| {
            let opts = WasmOptions {
                batch: 4,
                through,
                ..WasmOptions::default()
            };
            let mut x = WasmExec::<Toy, _>::new(
                Table {
                    jumps,
                    ..Table::default()
                },
                opts,
            );
            let codes: Vec<Code> = (0..4).map(|k| x.compile(&block(k))).collect();
            link(&mut x, codes[0], 0, codes[1]);
            (x.opts, x.regrouping(), x.host.last.clone())
        };
        let has = |m: &[u8]| m.windows(5).any(|w| w == b"\x04jump");
        let (asked, regroups, module) = made(false, true);
        assert!(!asked.through && regroups && !has(&module));
        let (_, regroups, module) = made(true, false);
        assert!(regroups && !has(&module));
        let (asked, regroups, module) = made(true, true);
        assert!(asked.through && !regroups && has(&module));
    }

    /// The browsers whose blocks go straight on into other functions, by their user agents.
    #[test]
    fn chromium_and_node_have_the_jumps_by_their_user_agents() {
        const APPLE: &str = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
        for (system, rest, has) in [
            ("Windows NT 10.0; Win64; x64", "Chrome/143.0.0.0 Safari/537.36", true),
            ("X11; Linux x86_64", "HeadlessChrome/143.0.0.0 Safari/537.36", true),
            (
                "Macintosh; Intel Mac OS X 10_15_7",
                "Version/26.0 Safari/605.1.15",
                false,
            ),
            (
                "iPhone; CPU iPhone OS 18_7 like Mac OS X",
                "CriOS/143.0 Mobile/15E148 Safari/604.1",
                false,
            ),
            (
                "iPhone; CPU iPhone OS 18_7 like Mac OS X",
                "FxiOS/146.0 Mobile/15E148 Safari/604.1",
                false,
            ),
        ] {
            assert_eq!(
                jumps_in(&alloc::format!("Mozilla/5.0 ({system}) {APPLE} {rest}")),
                has,
                "{rest}"
            );
        }
        assert!(!jumps_in(
            "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0"
        ));
        assert!(jumps_in("Node.js/25") && jumps_in(""));
    }

    /// An engine without tail calls gets modules without one, the same as with the links left to the run; the blocks
    /// are in the table and none is placed again.
    #[test]
    fn an_engine_without_tail_calls_gets_modules_without_them() {
        /// The table's host, its modules kept, with tail calls or without.
        struct Kept(Table, Vec<Vec<u8>>, bool);
        impl Host<Toy> for Kept {
            fn instantiate(&mut self, m: &[u8], n: u32) -> Result<u32, &'static str> {
                self.1.push(m.to_vec());
                self.0.instantiate(m, n)
            }

            fn tail_calls(&self) -> bool {
                self.2
            }

            fn call(&mut self, _: u32, _: u32, _: &mut Ctx<'_, Toy>) -> i64 {
                0
            }
        }
        let made = |tail_calls: bool, in_function: bool| {
            let mut x = WasmExec::<Toy, Kept>::new(
                Kept(Table::default(), Vec::new(), tail_calls),
                WasmOptions {
                    in_function,
                    ..WasmOptions::default()
                },
            );
            let codes: Vec<Code> = (0..3).map(|k| x.compile(&block(k))).collect();
            x.flush();
            assert!(codes.iter().all(|c| matches!(x.slots[c.0 as usize], Slot::Ready(..))));
            assert_eq!(x.regrouping(), tail_calls && in_function);
            x.host.1
        };
        assert_eq!(made(false, true), made(true, false));
        assert_ne!(made(false, true), made(true, true));
    }

    /// A block made away is given bare, its IR left in the answer until its first entry asks for its safe code, the
    /// same as of the block made here; asked for whole, it is given whole. In the table, it holds none.
    #[test]
    fn a_block_made_away_leaves_its_ir_in_the_answer() {
        use ngfxe_xlat::wire::Make;
        use ngfxe_xlat_testkit::run::Identity;
        use ngfxe_xlat_testkit::toy::{Machine, Maker, scenario};
        /// Modules away, blocks made by the second worker's maker at once.
        #[derive(Default)]
        struct Second(Away, Vec<(u64, Vec<u8>)>);
        impl Host<Toy> for Second {
            fn instantiate(&mut self, m: &[u8], n: u32) -> Result<u32, &'static str> {
                self.0.instantiate(m, n)
            }

            fn submit(&mut self, m: Vec<u8>, n: u32) -> Submit {
                self.0.submit(m, n)
            }

            fn poll(&mut self) -> Option<(u32, Result<u32, &'static str>)> {
                self.0.poll()
            }

            fn call(&mut self, _: u32, _: u32, _: &mut Ctx<'_, Toy>) -> i64 {
                0
            }

            fn make(&mut self, id: u64, job: Vec<u8>) -> bool {
                self.1.push((id, crate::maker::Maker::<Toy, Maker>::new().make(&job)));
                true
            }

            fn made(&mut self) -> Option<(u64, Vec<u8>)> {
                self.1.pop()
            }
        }
        let (program, _, _) = scenario();
        let m = Machine::new(&program);
        let id = Identity { at: 0x40, pc: 0x40 };
        let Made::Block(direct, hash) = Maker.make(&m.copies(id)) else {
            panic!("no block there")
        };
        let mut x = WasmExec::<Toy, Second>::new(Second::default(), WasmOptions::default());
        for whole in [false, true] {
            Executor::whole(&mut x, whole);
            assert!(x.make_copied(1, &m.copies(id), &|| Made::Lost));
            let mut back = Vec::new();
            x.made(&mut back);
            let (_, made, code) = back.pop().expect("an answer");
            let (Made::Block(b, h), Some(c)) = (made, code) else {
                panic!("no block came back")
            };
            assert_eq!(h, hash);
            assert_eq!(b.func, if whole { direct.func.clone() } else { direct.func.bare() });
            assert_eq!(b.func.size(), direct.func.size());
            let Slot::Waiting { ir: Some(ir), .. } = &x.slots[c.0 as usize] else {
                panic!("it waits for its module")
            };
            assert!(matches!(ir, Ir::Answer(..)));
            assert_eq!(ir.read::<Toy>().as_deref(), Some(&direct.func));
            assert!(x.ready(&c), "its safe code is made from there");
            assert!(matches!(
                x.slots[c.0 as usize],
                Slot::Waiting {
                    safe: Some(_),
                    ir: None,
                    ..
                }
            ));
        }
        x.flush();
        x.host.0.ready = usize::MAX;
        x.poll();
        assert!(x.slots.iter().all(|s| matches!(s, Slot::Ready(..))));
    }

    #[test]
    fn blocks_are_divided_in_order_and_under_the_functions_size() {
        assert!(functions_of(&[], 10).is_empty());
        assert_eq!(functions_of(&[3, 3, 4, 1], 10), [0..3, 3..4]);
        assert_eq!(functions_of(&[20, 1, 9, 20], 10), [0..1, 1..3, 3..4]);
        assert_eq!(functions_of(&[1, 1], 0), [0..1, 1..2]);
    }
}
