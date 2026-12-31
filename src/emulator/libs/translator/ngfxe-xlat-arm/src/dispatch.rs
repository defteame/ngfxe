// SPDX-License-Identifier: MPL-2.0

//! **The dispatcher**: an ARM guest's blocks ([`ArmGuest`]: the ARM7TDMI's or the TI925T's) by pc and state ([`key`]),
//! made at the hot count here or away from their [`crate::copies`], run within a budget of the guest's unit
//! ([`ArmGuest::UNIT`]: the ARM7TDMI's steps, the TI925T's eighths of a cycle), and dropped when their code is written.
//!
//! **Chaining**: a static exit links to the block at its target. A computed exit (`BX`, `POP {pc}`, `MOV pc`,
//! `LDR pc`, `ADD pc`) is a chain point whose ways check the exit pc and state in turn; where none holds, the run
//! loop's lookup reads the jump cache. **No link and no lookup leads into a stop** ([`Dispatcher::set_stops`]).
//!
//! **Exact**: the dispatcher decides which steps run translated, never what a step does. Every block is exact at every
//! exit, and a block made from copies is checked against the code as it stands when it comes back ([`Copies::hash`]).
//!
//! **Kept by content**: a block is a function of its code and literal bytes, its key, the windows it was made under and
//! the source's leave to translate each of its instructions ([`Src::ok`]). Where code may have changed with no write the
//! machine hears of (a load, a power-on, more writes than are kept, a changed view, the blocks carried into another
//! machine), the machine moves the code epoch ([`Dispatcher::revalidate`]) and keeps its blocks: each is checked at its
//! first entry after ([`Dispatcher::enter`]): kept where its bytes hash the same, its windows still hold and the source
//! lets each of its instructions run translated; dropped where its bytes or windows differ; and held, not run, while an
//! instruction may not run translated yet (the UPP's poll detector has not seen it since its reset).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::Cell;

use ngfxe_xlat::blocks::{Blocks, Ref};
use ngfxe_xlat::build::{ExitKind, ExitSite};
use ngfxe_xlat::exec::{AGAIN, Caps, Ctx, Executor, KeyCheck, LATER, Left, Link, Lookup, MAKINGS, Made, MadeBack};
use ngfxe_xlat::frame::Frame;
use ngfxe_xlat::frame::{INSTR, NCTR, STEPS};
use ngfxe_xlat::guest::{Block as _, Guest};
use ngfxe_xlat::util::FxMap;

use crate::copies::{Copied, Copier, Copies};
use crate::front::{Block, FrontOptions, ResumeSite, Src, Window};
use crate::guest::Arm7;
use crate::guests::ArmGuest;

pub mod listed;
mod store;
pub use store::{Record, records_bytes, records_of};

/// A block's identity: its pc, its state in bit 0 (a Thumb pc is even, an ARM one a multiple of 4).
#[must_use]
pub const fn key(pc: u32, thumb: bool) -> u32 {
    pc | thumb as u32
}

/// The jump cache's slots, as a power of two.
const JC_BITS: u32 = 14;
/// The heat table's slots, as a power of two.
const HC_BITS: u32 = 16;
/// The rounds a making away may take before the machine's thread makes the block.
const MAX_ROUNDS: u8 = 4;
/// The decline table's slots ([`DispatchOptions::decline`]), as a power of two.
const DC_BITS: u32 = 12;
/// The runs from a key [`DispatchOptions::decline`] weighs at a time.
pub const DECLINE_RUNS: u8 = 8;
/// ... and from a key on probation after a decline (one short pair declines it again).
pub const PROBATION_RUNS: u8 = 2;
/// A declined key's first wait in meetings (doubled at each further decline, up to `1 << DECLINE_DOUBLINGS` times).
pub const DECLINE_WAIT: u32 = 256;
/// The doublings of a declined key's wait.
pub const DECLINE_DOUBLINGS: u8 = 8;

/// A key's runs as [`DispatchOptions::decline`] weighs them.
#[derive(Clone, Copy)]
struct Decline {
    key: u32,
    /// The runs weighed so far (up to [`DECLINE_RUNS`]).
    runs: u8,
    /// Its declines so far (the wait's doubling).
    times: u8,
    /// Their steps.
    steps: u32,
    /// Its meetings left before it is tried again (0: not declined).
    wait: u32,
}

/// A slot of the decline table holding no key.
const NO_DECLINE: Decline = Decline {
    key: u32::MAX,
    runs: 0,
    times: 0,
    steps: 0,
    wait: 0,
};

/// The decline table's slot of key `k`.
#[inline]
const fn dc_slot(k: u32) -> usize {
    ((k.wrapping_mul(0x9E37_79B1)) >> (32 - DC_BITS)) as usize
}

/// A block's resume point of entry `e` (1-based; usually the `e`-th, unless the front end dropped one before it).
#[inline]
fn resume_of(resumes: &[ResumeSite], e: u16) -> Option<&ResumeSite> {
    resumes
        .get(usize::from(e).wrapping_sub(1))
        .filter(|p| p.entry == e)
        .or_else(|| resumes.iter().find(|p| p.entry == e))
}

/// The heat table's slot of key `k`: its halfword index within a 128 KiB span, mixed with a hash of the bits above,
/// so consecutive instructions share a cache line and code a span apart does not share slots.
#[inline]
const fn hc_slot(k: u32) -> usize {
    (((k >> 1) ^ (k >> (HC_BITS + 1)).wrapping_mul(0x9E37_79B1)) & ((1 << HC_BITS) - 1)) as usize
}

/// The meetings of other keys a heat slot's key outlasts beyond twice its own ([`Heat::takes`]).
const PATIENCE: u32 = 64;

/// A slot of the heat table: the key it counts.
#[derive(Clone, Copy)]
struct Heat {
    key: u32,
    /// Its meetings (0: none counted, or its block is there or in the making).
    met: u16,
    /// The meetings of other keys at this slot since it came.
    others: u16,
}

/// A slot of the heat table counting no key.
const NO_HEAT: Heat = Heat {
    key: u32::MAX,
    met: 0,
    others: 0,
};

impl Heat {
    /// Whether the slot counts key `k`, which takes it where it counts nothing or its key is met too rarely: others were
    /// there more than twice as often as it, and [`PATIENCE`] times more. Two keys that take turns would otherwise start
    /// each other's count again at every meeting, and neither ever got its block.
    #[inline]
    fn takes(&mut self, k: u32) -> bool {
        if self.key == k {
            return true;
        }
        if self.met != 0 {
            self.others = self.others.saturating_add(1);
            if u32::from(self.others) <= 2 * u32::from(self.met) + PATIENCE {
                return false;
            }
        }
        *self = Heat { key: k, ..NO_HEAT };
        true
    }
}

/// The jump cache's slot of key `k`.
#[inline]
const fn jc_slot(k: u32) -> usize {
    ((k.wrapping_mul(0x9E37_79B1)) >> (32 - JC_BITS)) as usize
}

/// The dispatcher's options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DispatchOptions {
    /// The meetings of a key before its block is made (64 made three times the blocks for no gain); above 65,535 none
    /// is.
    pub hot: u32,
    /// The blocks journal their writes (the lockstep's).
    pub journal: bool,
    /// The IR's clean-up on each block made ([`crate::front::FrontOptions::clean`]).
    pub clean: bool,
    /// ... with its width rules ([`crate::front::FrontOptions::widths`]).
    pub widths: bool,
    /// A making away whose copies lack a page is made again with it. Off by default: the shorter block is exact and
    /// ready a round sooner (measured, 1.2–2.6 % fewer instructions on the machine's thread).
    pub rounds: bool,
    /// The static branches its blocks follow ([`crate::front::FrontOptions::follow`]).
    pub follow: u8,
    /// Its blocks end at another block's entry ([`crate::front::FrontOptions::split`]; makings on the machine's thread
    /// only).
    pub split: bool,
    /// Resume points ([`crate::front::FrontOptions::resumes`]; only with `Caps::resumes`): a key inside a live block is
    /// entered there instead of getting its own block.
    pub resumes: bool,
    /// A key whose last [`DECLINE_RUNS`] runs averaged fewer steps than this is left to the interpreter for a wait
    /// ([`DECLINE_WAIT`]), then weighed again on probation ([`Dispatcher::ran_from`]). 0: never.
    pub decline: u16,
    /// The makings away at most, those handed off [`ahead`](Dispatcher::ahead) among them: a key just hot beyond them
    /// asks again after [`LATER`] meetings more, so of many hot at once those met most come first. 0: no limit, nor
    /// where the answers come late ([`Caps::answers_soon`](ngfxe_xlat::exec::Caps::answers_soon)).
    pub makings: u32,
}

impl Default for DispatchOptions {
    fn default() -> DispatchOptions {
        DispatchOptions {
            hot: 1024,
            journal: false,
            clean: true,
            widths: true,
            rounds: false,
            follow: 2,
            split: false,
            resumes: false,
            decline: 0,
            makings: MAKINGS,
        }
    }
}

/// A block as the dispatcher keeps it.
struct Kept<C> {
    code: C,
    key: u32,
    spans: Vec<(u32, u32)>,
    /// The executor's handle of its code (the run loop's lookup).
    handle: u64,
    exits: Vec<ExitSite>,
    chains: Vec<u16>,
    need: u64,
    flips: Vec<u16>,
    dyns: Vec<u16>,
    /// Each chain point's next way to set (a computed exit's round robin).
    ways: Vec<u8>,
    /// Its state.
    thumb: bool,
    /// Its resume points ([`Block::resumes`]).
    resumes: Vec<ResumeSite>,
    /// The content hash of its spans as made ([`Copies::hash`]).
    hash: u64,
    /// The code epoch it was last found unchanged at ([`Dispatcher::revalidate`]).
    verified: u64,
    /// The code epoch its bytes and windows were last found the same at, its instructions not all runnable yet: a
    /// later check in that epoch asks only those ([`Verdict::NotYet`]).
    hashed: u64,
    /// Its instructions ([`Block::len`]): its first spans hold them, the rest are its literals.
    insns: u32,
    /// The windows it was made under: an index into [`Dispatcher::win_sets`].
    wins: u16,
    /// Its checks in a row that found an instruction the source does not let a block run yet ([`Src::ok`]).
    waits: u32,
    /// Its place in the order the run first used its blocks: made here, or found unchanged at its first entry where it
    /// came from a store (`u32::MAX`: not used yet). A store loads in this order ([`Dispatcher::records`]).
    first: u32,
    /// The block as the wire carries it, while its dispatcher keeps records for a store ([`Dispatcher::record`]).
    wire: Option<Box<[u8]>>,
}

impl<C> Kept<C> {
    /// The state its static exit at `site` leaves in ([`Block::exit_thumb`]'s rule).
    fn exit_thumb(&self, site: u16) -> bool {
        crate::front::exit_thumb(self.thumb, &self.flips, site)
    }

    /// Whether the source lets each of its instructions run translated now ([`Src::ok`]). Its first spans are its code,
    /// `insns` instructions of its state's width; where they do not add up to that, every halfword of every span is
    /// asked (a literal the source refuses then holds it back: slower, never wrong).
    fn runnable(&self, src: &dyn Src) -> bool {
        let width = if self.thumb { 2 } else { 4 };
        let mut left = self.insns;
        for &(lo, hi) in &self.spans {
            if left == 0 {
                return true;
            }
            let n = hi.wrapping_sub(lo) / width;
            if n > left || n * width != hi.wrapping_sub(lo) {
                break;
            }
            if !(0..n).all(|i| src.ok(lo.wrapping_add(i * width))) {
                return false;
            }
            left -= n;
        }
        if left == 0 {
            return true;
        }
        self.spans
            .iter()
            .all(|&(lo, hi)| (lo & !1..hi).step_by(2).all(|a| src.ok(a)))
    }
}

/// A making away in flight.
struct Away {
    key: u32,
    /// The flushes before it ([`Dispatcher::flush`]: a block made before one is never kept).
    flushes: u64,
    rounds: u8,
    /// The code epoch it was handed away at: a block back in a later one is checked at its first entry.
    epoch: u64,
    /// The windows its copies hold (an index into [`Dispatcher::win_sets`]).
    wins: u16,
    /// The places its copies hold that ask the run's devices ([`Dispatcher::set_far`]).
    far: Vec<u32>,
}

/// What a block's check by content found ([`Dispatcher::enter`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Its bytes hash the same, its windows hold and every instruction may run translated: it runs.
    Kept,
    /// Its bytes or its windows changed: it is dropped.
    Stale,
    /// An instruction may not run translated yet: it is held, and dropped after a hot count's worth of checks.
    NotYet,
}

/// What the dispatcher did (never saved).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Blocks made (here and away).
    pub made: u64,
    /// Runs and links entered at a block's resume point.
    pub resumed: u64,
    /// Makings put off: their key just past one in flight ([`DispatchOptions::resumes`]).
    pub deferred: u64,
    /// Makings put off: enough of them away ([`DispatchOptions::makings`]).
    pub put_off: u64,
    /// Makings at a key's first meeting, for its place on the list ([`listed`]).
    pub listed: u64,
    /// Of them, those handed off before it ([`Dispatcher::ahead`]).
    pub ahead: u64,
    /// Entries of the list whose code had changed.
    pub unlike: u64,
    /// Of `made`, those made away from the machine's thread.
    pub made_away: u64,
    /// Further rounds of makings away (copies that lacked a page).
    pub rounds: u64,
    /// Blocks dropped on return: their code was written since their copies.
    pub stale: u64,
    /// Makings refused (the interpreter's there).
    pub failed: u64,
    /// Instructions in the blocks made.
    pub insns: u64,
    /// ... and their IR instructions, prologue and epilogue included (what the executor compiles).
    pub ir: u64,
    /// Runs.
    pub runs: u64,
    /// Steps the runs ran.
    pub steps: u64,
    /// Links followed in the blocks' code (the lookup's among them).
    pub hops: u64,
    /// Links set.
    pub links: u64,
    /// Runs that ended at a side exit (a TLB miss, a guard).
    pub sides: u64,
    /// Blocks dropped (their code written, a flush, a new stop inside them).
    pub dropped: u64,
    /// ... of them because a new stop lay inside them.
    pub through_stop: u64,
    /// Flushes.
    pub flushes: u64,
    /// Declines ([`DispatchOptions::decline`]).
    pub declined: u64,
    /// Code epochs moved ([`Dispatcher::revalidate`]).
    pub revalidations: u64,
    /// Blocks checked by content after the code epoch moved ([`Dispatcher::enter`]).
    pub checked: u64,
    /// ... and dropped there: their bytes or windows changed.
    pub changed: u64,
    /// Checks that held a block back: an instruction of it may not run translated yet ([`Src::ok`]).
    pub not_yet: u64,
    /// Blocks dropped after a hot count's worth of such checks.
    pub given_up: u64,
    /// Blocks it held when it was carried into another machine ([`Dispatcher::carried_in`]).
    pub carried: u64,
    /// Blocks taken from a store ([`Dispatcher::preload`]), compiled and held to be checked at their first entry.
    pub loaded: u64,
    /// A store's records it could not read back (another build's bytes): left to be made as they turn hot.
    pub unread: u64,
}

/// What the dispatcher holds at a key ([`Dispatcher::probe`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// A block ready to run, at its start (0) or at one of its resume points (`n`: its `n`-th).
    Ready(Ref, u16),
    /// A block made before the code epoch last moved, not checked since ([`Dispatcher::enter`] checks it).
    Unchecked(Ref, u16),
    /// A block whose code is not ready yet, or a making in flight.
    Busy,
    /// Nothing: its meetings count toward the hot count ([`Dispatcher::meet`]).
    Cold,
}

impl Probe {
    /// The block ready to run, if one is (an unchecked one is not, until [`Dispatcher::enter`] checks it).
    #[must_use]
    pub const fn ready(self) -> Option<(Ref, u16)> {
        match self {
            Probe::Ready(r, e) => Some((r, e)),
            Probe::Unchecked(..) | Probe::Busy | Probe::Cold => None,
        }
    }
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ran {
    /// Its counters (the exit's own part added).
    pub counters: [u64; NCTR],
    /// The next instruction's pc.
    pub pc: u32,
    /// Its state.
    pub thumb: bool,
    /// How the last block left.
    pub kind: ExitKind,
    /// The straight-line part of the budget's counter ([`ArmGuest::UNIT`]) of the resume point the run entered at (0 at
    /// a block's start): the frame's counter runs this far ahead of the run's own.
    pub owed: u64,
}

impl Ran {
    /// A side exit: the instruction at [`Ran::pc`] is the interpreter's.
    #[must_use]
    pub fn side(&self) -> bool {
        self.kind == ExitKind::Side
    }
}

/// The run loop's lookup (`ngfxe_xlat::exec::Lookup`): where no link holds, the jump cache's block at the exit's pc
/// and state (never a stop), entered like a link.
struct Looker<'a, C> {
    blocks: &'a Blocks<u32, Kept<C>>,
    jc: &'a [(u32, u64, u16)],
    stops: &'a [u32],
    first: Ref,
    found: &'a Cell<u64>,
}

impl<G: ArmGuest, C> Lookup<G> for Looker<'_, C> {
    fn next(
        &self,
        left: Left,
        site: u16,
        regs: &mut G::Regs,
        frame: &mut Frame<G::Part>,
        ready: &mut dyn FnMut(u64) -> bool,
    ) -> Option<u64> {
        // the dispatcher sets a link where a way is free, and follows every other exit itself
        if left != Left::Linked {
            return None;
        }
        let src = if frame.head.last != 0 {
            Ref::from_bits(frame.head.last)
        } else {
            self.first
        };
        let v = self.blocks.get(src)?;
        let ex = v.exits.get(usize::from(site))?;
        if ex.kind != ExitKind::End {
            return None;
        }
        let counter = frame.head.counters[G::UNIT].wrapping_add(ex.counts[G::UNIT] as u64);
        if counter >= frame.head.budget {
            return None;
        }
        let (pc, thumb) = match ex.pc {
            Some(pc) => (pc, v.exit_thumb(site)),
            None => G::exit(regs),
        };
        let k = key(pc, thumb);
        let (jk, bits, e) = self.jc[jc_slot(k)];
        if jk != k || self.stops.contains(&k) {
            return None;
        }
        let t = Ref::from_bits(bits);
        let tv = self.blocks.get(t)?;
        if counter.wrapping_add(tv.need) > frame.head.budget || !ready(tv.handle) {
            return None;
        }
        let owed = if e == 0 {
            [0; NCTR]
        } else {
            resume_of(&tv.resumes, e)?.counts
        };
        G::set_exit(regs, pc, thumb);
        frame.head.enter_hop(
            core::array::from_fn(|i| ex.counts[i] - owed[i]),
            u64::from(e),
            0,
            t.bits(),
        );
        self.found.set(self.found.get() + 1);
        Some(tv.handle)
    }
}

/// The dispatcher of guest `G` over executor `E`.
pub struct Dispatcher<E: Executor<G>, G: ArmGuest = Arm7> {
    /// The executor.
    pub exec: E,
    /// Its options.
    pub opts: DispatchOptions,
    blocks: Blocks<u32, Kept<E::Code>>,
    /// The heat of keys with no block: direct-mapped, tagged by key.
    hc: Box<[Heat]>,
    /// The list of its blocks for a later session, where one is kept ([`Dispatcher::keep_list`]).
    list: Option<Box<listed::List>>,
    /// Keys whose making failed (until their code is written).
    failed: FxMap<u32, ()>,
    /// Makings away in flight, by id; and the key each is for.
    away: FxMap<u64, Away>,
    awaiting: FxMap<u32, u64>,
    next_id: u64,
    /// The jump cache: block keys and references, direct-mapped by key.
    jc: Box<[(u32, u64, u16)]>,
    /// The stops' keys ([`Dispatcher::set_stops`]).
    stops: Vec<u32>,
    /// The places whose loads are asked of the run's devices, ascending ([`Dispatcher::set_far`]).
    far: Vec<u32>,
    /// Keys inside live blocks' code, with each one's block and entry ([`DispatchOptions::resumes`]).
    resume_at: FxMap<u32, (Ref, u16)>,
    /// The invalidations so far.
    epoch: u64,
    /// The frame.
    pub frame: Box<Frame<G::Part>>,
    /// The register file (its soft TLB inside).
    pub regs: Box<G::Regs>,
    /// The counts.
    pub stats: Stats,
    /// The run loop's lookups answered.
    looked: Cell<u64>,
    /// Why the blocks made ended: each reason, the blocks it ended (diagnostics).
    pub ends: FxMap<&'static str, u64>,
    /// The makings back from away, a buffer.
    back: Vec<MadeBack<Block, E::Code>>,
    /// The runs between two askings for them ([`Caps::ask_every`](ngfxe_xlat::exec::Caps::ask_every); at least one, fixed
    /// for the executor's life), and the runs since the last.
    ask_every: u32,
    unasked: u32,
    /// The makings away come back within a run ([`Caps::answers_soon`]), as the executor said when last asked.
    soon: bool,
    /// Spans of blocks kept since [`Dispatcher::take_fresh_spans`].
    fresh: Vec<(u32, u32)>,
    /// The decline table ([`DispatchOptions::decline`]): direct-mapped, tagged by key.
    dc: Box<[Decline]>,
    /// The executor follows links in its code ([`Caps::chains`](ngfxe_xlat::exec::Caps::chains); fixed for its life).
    exec_chains: bool,
    /// The links a chain point holds in the executor's code ([`Caps::link_ways`](ngfxe_xlat::exec::Caps::link_ways));
    /// at least one, fixed for its life.
    exec_ways: usize,
    /// The code epoch ([`Dispatcher::revalidate`]): a block not found unchanged at it is checked at its next entry.
    code_epoch: u64,
    /// The window lists its blocks were made under, each once ([`Kept::wins`]).
    win_sets: Vec<Vec<Window>>,
    /// Each set's last check against the source's windows: the code epoch it was found to hold at (`u64::MAX`: not
    /// at this one).
    win_held: Vec<u64>,
    /// The next place in the order of first use ([`Kept::first`]).
    first_seq: u32,
    /// Writes a block's wire bytes, while records are kept for a store ([`Dispatcher::record`]).
    recorder: Option<store::PutBlock>,
    /// Reads a record's block back ([`Dispatcher::preload`]).
    decoder: Option<store::GetBlock>,
    /// A store's records not taken in yet, in the order of first use ([`Dispatcher::preload`]), and their keys.
    pending: alloc::collections::VecDeque<Record>,
    pending_keys: FxMap<u32, ()>,
    /// The reasons read back with them.
    reasons: ngfxe_xlat::wire::Reasons,
}

/// Whether every window of `made` lies inside one of `now` with the same wait states: a block made under `made` is
/// the same under `now` (its own window, its static exits' and the windows its computed exits check are all there,
/// alike; a window `now` adds is one its guards leave to the interpreter).
fn windows_hold(made: &[Window], now: &[Window]) -> bool {
    made.iter()
        .all(|m| now.iter().any(|n| n.base <= m.base && m.end <= n.end && n.ws == m.ws))
}

impl<E: Executor<G>, G: ArmGuest> Dispatcher<E, G> {
    /// A dispatcher over `exec`.
    pub fn new(exec: E, mut opts: DispatchOptions) -> Dispatcher<E, G> {
        let caps = exec.caps();
        // resume points only for an executor that runs a block from them
        opts.resumes &= caps.resumes;
        let mut frame: Box<Frame<G::Part>> = Frame::new();
        frame.head.link_gen = 1;
        Dispatcher {
            exec,
            opts,
            blocks: Blocks::new(),
            hc: alloc::vec![NO_HEAT; 1 << HC_BITS].into_boxed_slice(),
            list: None,
            failed: FxMap::default(),
            away: FxMap::default(),
            awaiting: FxMap::default(),
            next_id: 1,
            jc: alloc::vec![(u32::MAX, 0, 0); 1 << JC_BITS].into_boxed_slice(),
            stops: Vec::new(),
            far: Vec::new(),
            resume_at: FxMap::default(),
            epoch: 0,
            frame,
            regs: G::regs(),
            stats: Stats::default(),
            looked: Cell::new(0),
            ends: FxMap::default(),
            back: Vec::new(),
            ask_every: caps.ask_every.max(1),
            unasked: 0,
            soon: caps.answers_soon,
            fresh: Vec::new(),
            dc: alloc::vec![NO_DECLINE; 1 << DC_BITS].into_boxed_slice(),
            exec_chains: caps.chains,
            exec_ways: usize::from(caps.link_ways).max(1),
            code_epoch: 0,
            win_sets: Vec::new(),
            win_held: Vec::new(),
            first_seq: 0,
            recorder: None,
            decoder: None,
            pending: alloc::collections::VecDeque::new(),
            pending_keys: FxMap::default(),
            reasons: ngfxe_xlat::wire::Reasons::default(),
        }
    }

    /// The index of window list `w` among the sets ([`Kept::wins`]), added if new.
    fn win_set(&mut self, w: Vec<Window>) -> u16 {
        if let Some(i) = self.win_sets.iter().position(|s| *s == w) {
            return u16::try_from(i).unwrap_or(u16::MAX);
        }
        self.win_sets.push(w);
        self.win_held.push(u64::MAX);
        u16::try_from(self.win_sets.len() - 1).unwrap_or(u16::MAX)
    }

    /// **Moves the code epoch**: code may have changed with no write the dispatcher hears of (a load, a power-on, more
    /// writes than the machine keeps, a changed view). Every block is kept, unchecked until its next entry
    /// ([`Dispatcher::enter`]), when its bytes are hashed again and its windows and instructions looked at; every link,
    /// the jump cache, the refusals and the declines go. A making in flight is checked the same way when it comes back.
    pub fn revalidate(&mut self) {
        self.code_epoch += 1;
        self.jc.fill((u32::MAX, 0, 0));
        self.frame.head.link_gen += 1;
        self.failed.clear();
        self.dc.fill(NO_DECLINE);
        self.stats.revalidations += 1;
    }

    /// **Taken into another machine** (the same executor, its code with it): every block is checked at its next entry
    /// as after a load ([`Dispatcher::revalidate`]), the register file's soft TLB and the frame's links start empty, and
    /// the heat and the stops start again (the new machine's own). Counts the blocks it brought.
    pub fn carried_in(&mut self) {
        self.revalidate();
        self.hc.fill(NO_HEAT);
        self.stops.clear();
        self.regs = G::regs();
        self.remark();
        self.stats.carried += self.blocks.len() as u64;
    }

    /// The code epoch now ([`Dispatcher::revalidate`]).
    #[must_use]
    pub const fn code_epoch(&self) -> u64 {
        self.code_epoch
    }

    /// The makings handed away and not taken back yet ([`Dispatcher::collect`]).
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.away.len()
    }

    /// **The checked entry at a key**: the block ready to run at (`pc`, `thumb`), as [`Dispatcher::probe`] finds it,
    /// one made before the code epoch moved checked first (kept, held or dropped): its bytes hashed through `src` and
    /// compared, its windows held against the source's, each of its instructions' leave asked. `None`: none ready, or
    /// the one there changed (dropped) or may not run yet (held).
    pub fn enter(&mut self, pc: u32, thumb: bool, src: &dyn Src) -> Option<(Ref, u16)> {
        match self.probe(pc, thumb) {
            Probe::Ready(r, e) => Some((r, e)),
            Probe::Unchecked(r, e) => match self.check(r, src) {
                Verdict::Kept => {
                    let k = key(pc, thumb);
                    if !self.stops.contains(&k) {
                        self.jc[jc_slot(k)] = (k, r.bits(), e);
                    }
                    Some((r, e))
                }
                Verdict::Stale | Verdict::NotYet => None,
            },
            Probe::Busy | Probe::Cold => None,
        }
    }

    /// Checks block `r`, made before the code epoch moved: kept (found unchanged at this epoch), dropped or held.
    fn check(&mut self, r: Ref, src: &dyn Src) -> Verdict {
        let epoch = self.code_epoch;
        let Some(k) = self.blocks.get(r) else {
            return Verdict::Stale;
        };
        if k.verified == epoch {
            return Verdict::Kept;
        }
        let same = k.hashed == epoch || {
            self.stats.checked += 1;
            let wins = usize::from(k.wins);
            let held = self.win_held.get(wins).is_some_and(|&e| e == epoch) || {
                let now = src.windows();
                let ok = self.win_sets.get(wins).is_some_and(|m| windows_hold(m, &now));
                if ok && let Some(h) = self.win_held.get_mut(wins) {
                    *h = epoch;
                }
                ok
            };
            held && Copies::<G>::hash(&k.spans, src) == k.hash
        };
        let verdict = if !same {
            Verdict::Stale
        } else if k.runnable(src) {
            Verdict::Kept
        } else {
            Verdict::NotYet
        };
        match verdict {
            Verdict::Kept => {
                let first = self.first_seq;
                let mut used = false;
                if let Some(k) = self.blocks.get_mut(r) {
                    k.verified = epoch;
                    k.waits = 0;
                    // a block from a store or another run, used here for the first time
                    if k.first == u32::MAX {
                        k.first = first;
                        used = true;
                    }
                }
                if used {
                    let _ = self.next_first();
                }
            }
            Verdict::Stale => {
                self.stats.changed += 1;
                self.drop_block(r);
            }
            Verdict::NotYet => {
                self.stats.not_yet += 1;
                let hot = self.opts.hot;
                let waits = self.blocks.get_mut(r).map_or(0, |k| {
                    k.hashed = epoch;
                    k.waits = k.waits.saturating_add(1);
                    k.waits
                });
                // held for as long as a key takes to turn hot: then its key is made again from what may run now
                if waits >= hot {
                    self.stats.given_up += 1;
                    self.drop_block(r);
                }
            }
        }
        verdict
    }

    /// Drops block `r` (unchecked since the code epoch moved, so nothing links to it in this generation).
    fn drop_block(&mut self, r: Ref) {
        if self.blocks.remove(r, |k| k.key).is_some() {
            self.stats.dropped += 1;
            self.purge_resumes();
        }
    }

    /// The run loop's lookups answered so far.
    #[must_use]
    pub fn looked(&self) -> u64 {
        self.looked.get()
    }

    /// The block ready at `pc` in state `thumb`, else `None`: [`Dispatcher::probe`], [`Dispatcher::meet`] and
    /// [`Dispatcher::make_hot`] in turn.
    pub fn find(&mut self, pc: u32, thumb: bool, src: &dyn Copier) -> Option<Ref> {
        match self.probe(pc, thumb) {
            Probe::Ready(r, 0) => Some(r),
            Probe::Unchecked(_, 0) => self.enter(pc, thumb, src).map(|(r, _)| r),
            Probe::Ready(..) | Probe::Unchecked(..) => None,
            Probe::Busy => None,
            Probe::Cold => {
                if self.meet(pc, thumb) {
                    self.make_hot(pc, thumb, src)
                } else {
                    None
                }
            }
        }
    }

    /// What the dispatcher holds at `pc` in state `thumb`, counting and making nothing.
    pub fn probe(&mut self, pc: u32, thumb: bool) -> Probe {
        let k = key(pc, thumb);
        let j = jc_slot(k);
        if self.jc[j].0 == k {
            let r = Ref::from_bits(self.jc[j].1);
            if self.blocks.get(r).is_some() {
                return Probe::Ready(r, self.jc[j].2);
            }
        }
        if let Some(&s) = self.blocks.slots_of(&k).first() {
            let r = self.blocks.current(s);
            let (ready, checked) = self.blocks.get(r).map_or((false, false), |b| {
                (self.exec.ready(&b.code), b.verified == self.code_epoch)
            });
            if !ready {
                return Probe::Busy;
            }
            if !checked {
                return Probe::Unchecked(r, 0);
            }
            if !self.stops.contains(&k) {
                self.jc[j] = (k, r.bits(), 0);
            }
            return Probe::Ready(r, 0);
        }
        // a key inside a live block's code: entered at its resume point
        if !self.resume_at.is_empty()
            && let Some(&(r, e)) = self.resume_at.get(&k)
        {
            match self.blocks.get(r) {
                Some(b) if self.exec.ready(&b.code) && b.verified != self.code_epoch => {
                    return Probe::Unchecked(r, e);
                }
                Some(b) if self.exec.ready(&b.code) => {
                    // the run loop's lookup finds it too
                    if !self.stops.contains(&k) {
                        self.jc[j] = (k, r.bits(), e);
                    }
                    return Probe::Ready(r, e);
                }
                Some(_) => return Probe::Busy,
                None => {
                    self.resume_at.remove(&k);
                }
            }
        }
        if !self.awaiting.is_empty() && self.awaiting.contains_key(&k) {
            return Probe::Busy;
        }
        // a store's record for the key, not taken in yet: taken in now, ahead of the others
        if !self.pending_keys.is_empty()
            && self.pending_keys.contains_key(&k)
            && let Some(r) = self.take_pending(k)
        {
            return match self.blocks.get(r) {
                Some(b) if self.exec.ready(&b.code) => Probe::Unchecked(r, 0),
                _ => Probe::Busy,
            };
        }
        Probe::Cold
    }

    /// The block the jump cache has at `pc` in state `thumb`, which [`Dispatcher::probe`] would answer first; `None`
    /// where it has none, or where [`Dispatcher::collect`] has something to do (its asking is counted here as there).
    /// For a machine that knows nothing else has changed since its last run.
    #[inline]
    pub fn again(&mut self, pc: u32, thumb: bool) -> Option<(Ref, u16)> {
        let away = !self.away.is_empty();
        if !self.pending.is_empty() || (away && self.unasked + 1 >= self.ask_every) {
            return None;
        }
        let k = key(pc, thumb);
        let (jk, bits, e) = self.jc[jc_slot(k)];
        let r = Ref::from_bits(bits);
        if jk != k || self.blocks.get(r).is_none() {
            return None;
        }
        self.unasked += u32::from(away);
        Some((r, e))
    }

    /// Counts a meeting of a key the heat already counts and returns `true` if it stays short of the hot count (the
    /// machine's cheapest test at a step's top); `false`, nothing counted, otherwise. A nonzero count in the key's slot
    /// means no block and no making in flight.
    #[inline]
    pub fn cold_meet(&mut self, pc: u32, thumb: bool) -> bool {
        let k = key(pc, thumb);
        let hot = self.opts.hot;
        let hs = &mut self.hc[hc_slot(k)];
        if hs.key == k && hs.met != 0 && u32::from(hs.met) + 1 < hot {
            hs.met = hs.met.saturating_add(1);
            return true;
        }
        false
    }

    /// Whether a meeting of (`pc`, `thumb`) falls in its decline's wait ([`DispatchOptions::decline`]), counting it
    /// down; the wait's last meeting is a try.
    #[inline]
    pub fn declined(&mut self, pc: u32, thumb: bool) -> bool {
        let k = key(pc, thumb);
        let d = &mut self.dc[dc_slot(k)];
        if d.key != k || d.wait == 0 {
            return false;
        }
        d.wait -= 1;
        d.wait != 0
    }

    /// Weighs a run of `steps` steps from (`pc`, `thumb`): every [`DECLINE_RUNS`] runs ([`PROBATION_RUNS`] on
    /// probation) a short average declines the key, doubling its wait; a good one resets the wait.
    pub fn ran_from(&mut self, pc: u32, thumb: bool, steps: u64) {
        let below = u32::from(self.opts.decline);
        if below == 0 {
            return;
        }
        let k = key(pc, thumb);
        let d = &mut self.dc[dc_slot(k)];
        if d.key != k {
            *d = Decline { key: k, ..NO_DECLINE };
        }
        d.runs += 1;
        d.steps = d.steps.saturating_add(u32::try_from(steps).unwrap_or(u32::MAX));
        if d.runs < if d.times == 0 { DECLINE_RUNS } else { PROBATION_RUNS } {
            return;
        }
        if d.steps < below * u32::from(d.runs) {
            d.wait = DECLINE_WAIT << d.times.min(DECLINE_DOUBLINGS);
            d.times = d.times.saturating_add(1);
            self.stats.declined += 1;
        } else {
            d.times = 0;
        }
        d.runs = 0;
        d.steps = 0;
    }

    /// Whether the making at (`pc`, `thumb`) was refused, so its instruction is the interpreter's until its code changes.
    #[inline]
    #[must_use]
    pub fn refused(&self, pc: u32, thumb: bool) -> bool {
        self.failed.contains_key(&key(pc, thumb))
    }

    /// Counts a meeting of a cold key ([`Probe::Cold`]); `true` at the hot count, when [`Dispatcher::make_hot`] follows, or
    /// at the first meeting of a key on the list ([`listed`]).
    pub fn meet(&mut self, pc: u32, thumb: bool) -> bool {
        let k = key(pc, thumb);
        let hs = &mut self.hc[hc_slot(k)];
        if hs.key != k {
            let taken = hs.takes(k);
            if self.list.as_deref_mut().is_some_and(|l| l.first(k)) {
                return true;
            }
            if !taken {
                return false;
            }
        }
        hs.met = hs.met.saturating_add(1);
        if u32::from(hs.met) < self.opts.hot {
            return false;
        }
        *hs = Heat { key: k, ..NO_HEAT };
        true
    }

    /// Makes the block of a key just hot, here or away; none where its making failed before or one is in flight.
    pub fn make_hot(&mut self, pc: u32, thumb: bool, src: &dyn Copier) -> Option<Ref> {
        let k = key(pc, thumb);
        let listed = self.list.as_deref_mut().is_some_and(|l| l.asked(k));
        if self.failed.contains_key(&k) || self.awaiting.contains_key(&k) {
            return None;
        }
        if listed {
            if self.list.as_deref_mut().is_none_or(|l| !l.holds(k, src)) {
                // other code than the list's: this meeting is its first
                let hs = &mut self.hc[hc_slot(k)];
                if hs.key == k {
                    hs.met = 1;
                }
                self.stats.unlike += 1;
                return None;
            }
            self.stats.listed += 1;
        }
        // with so many away the executor isn't asked: they were its own to take, and what it said then stands
        if self.soon && self.opts.makings != 0 && self.away.len() >= self.opts.makings as usize {
            self.stats.put_off += 1;
            self.stats.listed -= u64::from(listed);
            let hs = &mut self.hc[hc_slot(k)];
            // a listed key whose slot counts another asks again at its next meeting
            if hs.key == k {
                hs.met = u16::try_from(self.opts.hot.saturating_sub(LATER)).unwrap_or(u16::MAX);
            }
            return None;
        }
        let caps = self.asked();
        if caps.makes_away {
            // with resume points, a key just past one in the making (same state, within its copies' bytes) likely
            // lies in that block: it waits half a hot count, then enters it at a resume point or is made
            if self.behind_one_away(k) {
                self.stats.deferred += 1;
                let half = u16::try_from(self.opts.hot / 2).unwrap_or(u16::MAX);
                let hs = &mut self.hc[hc_slot(k)];
                if hs.key == k {
                    // a listed one asks again at its next meeting
                    *hs = if listed { NO_HEAT } else { Heat { met: half, ..*hs } };
                }
                self.stats.listed -= u64::from(listed);
                return None;
            }
            return self.make_away(k, src, caps);
        }
        self.make_here(k, pc, thumb, src)
    }

    /// What the executor says of its makings now ([`Executor::caps`]), kept for those put off.
    pub(super) fn asked(&mut self) -> Caps {
        let caps = self.exec.caps();
        self.soon = caps.answers_soon;
        caps
    }

    /// Whether key `k` lies just past one in the making, in the same state and within its copies' bytes: that block may hold
    /// it.
    fn behind_one_away(&self, k: u32) -> bool {
        self.opts.resumes
            && self
                .awaiting
                .keys()
                .any(|&a| a & 1 == k & 1 && k > a && k - a < crate::copies::COPIED)
    }

    /// Hands key `k`'s making away with copies of the code it may read, to an executor that said `caps` just now.
    fn make_away(&mut self, k: u32, src: &dyn Copier, caps: Caps) -> Option<Ref> {
        let mut copies = Copies::<G>::take(src, k & !1);
        if self.opts.split {
            // the entries of the blocks whose keys lie in the copied pages
            let pages: Vec<u32> = copies.pages().collect();
            let mut keys: Vec<u32> = self
                .blocks
                .iter()
                .map(|b| b.key)
                .chain(self.awaiting.keys().copied())
                .filter(|&e| pages.contains(&(e & !(crate::copies::CODE_PAGE - 1))))
                .collect();
            keys.dedup();
            copies.set_entries(keys);
        }
        self.hand_away(k, copies, 0, src, caps)
    }

    /// Makes key `k`'s block on the machine's thread; ready or not.
    fn make_here(&mut self, k: u32, pc: u32, thumb: bool, src: &dyn Src) -> Option<Ref> {
        let opts = self.make_opts();
        let made = {
            let with = Entries {
                src,
                dispatcher: &*self,
            };
            G::make(&with, pc, thumb, &opts)
        };
        match made {
            Ok(b) => {
                let code = self.exec.compile(b.func());
                let hash = Copies::<G>::hash(&b.spans, src);
                let wins = self.win_set(src.windows());
                if let Some(l) = self.list.as_deref_mut() {
                    l.made(k, src);
                }
                let r = self.keep(k, b, code, (hash, wins, true));
                let ready = self.blocks.get(r).is_some_and(|b| self.exec.ready(&b.code));
                ready.then_some(r)
            }
            Err(why) => {
                self.refuse(k, why);
                None
            }
        }
    }

    /// Hands key `k`'s making to the executor as a job or as data (`Executor::make_copied`, the browser's second
    /// worker); made here when the executor takes neither.
    fn hand_away(&mut self, k: u32, copies: Copies<G>, rounds: u8, src: &dyn Copier, caps: Caps) -> Option<Ref> {
        let (pc, thumb) = (k & !1, k & 1 != 0);
        let wins = self.win_set(copies.parts().0.to_vec());
        let mut copies = copies;
        copies.set_far(self.far.clone());
        let making = Copied {
            pc,
            thumb,
            opts: self.make_opts(),
            rounds: self.opts.rounds && caps.rounds_away,
            copies,
        };
        let id = self.next_id;
        self.next_id += 1;
        let taken = if caps.makes_from_copies {
            self.exec.make_copied(id, &making, &|| making.make())
        } else {
            self.exec.make_away(id, Box::new(move || making.make()))
        };
        if !taken {
            return self.make_here(k, pc, thumb, src);
        }
        self.away.insert(
            id,
            Away {
                key: k,
                flushes: self.stats.flushes,
                rounds,
                epoch: self.code_epoch,
                wins,
                far: self.far.clone(),
            },
        );
        self.awaiting.insert(k, id);
        None
    }

    /// Takes the makings that came back (called at each run's top, asking the executor as often as it wants to be asked):
    /// a block is kept unless its code changed since its copies (checked by content: its pages were not marked as code
    /// while it was away). One handed away before the code epoch last moved is kept unchecked, and checked at its first
    /// entry ([`Dispatcher::enter`]). A store's records waiting are taken in a few at a time first
    /// ([`Dispatcher::preload`]).
    pub fn collect(&mut self, src: &dyn Copier) {
        if !self.pending.is_empty() {
            self.feed();
        }
        if self.away.is_empty() {
            return;
        }
        self.unasked += 1;
        if self.unasked < self.ask_every {
            return;
        }
        self.unasked = 0;
        let mut back = core::mem::take(&mut self.back);
        // a record's wire bytes need the blocks' code here
        self.exec.whole(self.recorder.is_some());
        self.exec.made(&mut back);
        for (id, made, code) in back.drain(..) {
            let Some(a) = self.away.remove(&id) else { continue };
            self.awaiting.remove(&a.key);
            let (pc, thumb) = (a.key & !1, a.key & 1 != 0);
            match made {
                Made::Block(b, hash) => {
                    // its code as it stands: a page not marked yet takes writes the epoch never hears of
                    if a.flushes != self.stats.flushes || Copies::<G>::hash(&b.spans, src) != hash {
                        self.stats.stale += 1;
                        continue;
                    }
                    // it holds a place that came to ask the devices, or stopped, while it was away: made again
                    if a.far != self.far && self.far_moved(&a.far, &b.spans) {
                        self.stats.stale += 1;
                        continue;
                    }
                    // a stop set inside it while it was away: made again
                    if self.stops.iter().any(|&s| holds_stop(a.key, &b.spans, s)) {
                        self.stats.through_stop += 1;
                        continue;
                    }
                    let code = match code {
                        Some(c) => c,
                        None => self.exec.compile(b.func()),
                    };
                    self.stats.made_away += 1;
                    if let Some(l) = self.list.as_deref_mut() {
                        l.made(a.key, src);
                    }
                    // made before the code epoch moved: checked at its first entry
                    self.keep(a.key, *b, code, (hash, a.wins, a.epoch == self.code_epoch));
                }
                Made::More(addrs) => {
                    if a.rounds + 1 >= MAX_ROUNDS {
                        let _ = self.make_here(a.key, pc, thumb, src);
                    } else {
                        self.stats.rounds += 1;
                        let mut c = Copies::<G>::take(src, pc);
                        c.add(src, &addrs);
                        let caps = self.asked();
                        let _ = self.hand_away(a.key, c, a.rounds + 1, src, caps);
                    }
                }
                Made::Failed(why) => self.refuse(a.key, why),
                Made::Lost => self.refuse(a.key, AGAIN),
            }
        }
        self.back = back;
    }

    fn refuse(&mut self, k: u32, why: &'static str) {
        *self.ends.entry(why).or_insert(0) += 1;
        self.failed.insert(k, ());
        self.stats.failed += 1;
    }

    /// Keeps block `b` of key `k`, made in this run, with its code; `meta`: its bytes' hash, its windows' set, and
    /// whether it stands checked at the code epoch now. Its wire bytes kept for a store where records are kept.
    fn keep(&mut self, k: u32, b: Block, code: E::Code, meta: (u64, u16, bool)) -> Ref {
        *self.ends.entry(b.why).or_insert(0) += 1;
        self.stats.made += 1;
        self.stats.insns += u64::from(b.len);
        self.stats.ir += b.func.size() as u64;
        let wire = self.recorder.map(|put| {
            let mut v = Vec::new();
            put(&b, &mut v);
            v.into_boxed_slice()
        });
        let first = self.next_first();
        self.hold(k, b, code, meta, (first, wire))
    }

    /// The next place in the order of first use ([`Kept::first`]).
    fn next_first(&mut self) -> u32 {
        let f = self.first_seq;
        self.first_seq = self.first_seq.saturating_add(1).min(u32::MAX - 1);
        f
    }

    /// Holds block `b` of key `k` with its code (made here or away, or taken from a store); `(hash, wins, checked)` as
    /// [`Dispatcher::keep`]'s, `(first, wire)` its place in the order of first use and its wire bytes.
    fn hold(
        &mut self,
        k: u32,
        mut b: Block,
        code: E::Code,
        (hash, wins, checked): (u64, u16, bool),
        (first, wire): (u32, Option<Box<[u8]>>),
    ) -> Ref {
        let handle = self.exec.handle(&code);
        self.fresh.extend_from_slice(&b.spans);
        let resumes = core::mem::take(&mut b.resumes);
        let kept = Kept {
            code,
            key: k,
            handle,
            resumes: Vec::new(),
            chains: b.func().chains.clone(),
            ways: alloc::vec![0; b.func().chains.len()],
            need: b.need(),
            thumb: b.thumb,
            spans: b.spans,
            exits: b.exits,
            flips: b.flips,
            dyns: b.dyns,
            hash,
            verified: if checked {
                self.code_epoch
            } else {
                self.code_epoch.wrapping_sub(1)
            },
            hashed: self.code_epoch.wrapping_sub(1),
            insns: b.len,
            wins,
            waits: 0,
            first,
            wire,
        };
        let r = self.blocks.insert(k, kept);
        // a block begins here: no other block's resume point stands for the key
        self.resume_at.remove(&k);
        if self.opts.resumes {
            let thumb = b.thumb;
            for p in &resumes {
                let rk = key(p.pc, thumb);
                if self.blocks.slots_of(&rk).is_empty() && !self.resume_at.contains_key(&rk) {
                    self.resume_at.insert(rk, (r, p.entry));
                    // its meetings are the block's now
                    let hs = &mut self.hc[hc_slot(rk)];
                    if hs.key == rk {
                        *hs = NO_HEAT;
                    }
                }
            }
            if let Some(kept) = self.blocks.get_mut(r) {
                kept.resumes = resumes;
            }
        }
        r
    }

    /// Forgets the resume points of blocks no longer live.
    fn purge_resumes(&mut self) {
        if !self.resume_at.is_empty() {
            let blocks = &self.blocks;
            self.resume_at.retain(|_, (r, _)| blocks.get(*r).is_some());
        }
    }

    /// The counters' straight-line part at block `r`'s entry `e` (none at its start).
    fn owed(&self, r: Ref, e: u16) -> [i64; NCTR] {
        if e == 0 {
            return [0; NCTR];
        }
        self.blocks
            .get(r)
            .and_then(|b| resume_of(&b.resumes, e))
            .map_or([0; NCTR], |p| p.counts)
    }

    /// How its blocks are made.
    fn make_opts(&self) -> FrontOptions {
        FrontOptions {
            journal: self.opts.journal,
            clean: self.opts.clean,
            widths: self.opts.widths,
            follow: self.opts.follow,
            split: self.opts.split,
            resumes: self.opts.resumes,
        }
    }

    /// The budget block `r` needs to be entered, in the guest's unit (`u64::MAX` for none).
    #[must_use]
    pub fn need(&self, r: Ref) -> u64 {
        self.blocks.get(r).map_or(u64::MAX, |b| b.need)
    }

    /// The spans of block `r` (its code and literals).
    #[must_use]
    pub fn spans(&self, r: Ref) -> &[(u32, u32)] {
        self.blocks.get(r).map_or(&[], |b| &b.spans)
    }

    /// One run from block `r`'s entry `e` (0 its start, `n` its `n`-th resume point) within `budget` (the guest's unit)
    /// over `mem` (the arena) and the run's `ports`: the exit applied, its successor linked. The frame's counters start
    /// at 0, so a run from a resume point also counts the point's straight-line part: its budget is raised by that part and
    /// its counters lose it at the end ([`Ran::owed`]). Starting them below 0 instead fails on an executor that does not
    /// keep the counters in the frame.
    pub fn run_with(&mut self, r: Ref, e: u16, mem: &mut [u8], ports: &mut G::Ports<'_>, budget: u64) -> Ran {
        let owed = self.owed(r, e);
        if e != 0 {
            self.stats.resumed += 1;
        }
        self.frame
            .head
            .start_run(budget.wrapping_add(owed[G::UNIT] as u64), u64::MAX, u64::from(e));
        self.stats.runs += 1;
        let ports = G::ports(ports, owed[G::UNIT] as u64);
        let looker = Looker {
            blocks: &self.blocks,
            jc: &self.jc,
            stops: &self.stops,
            first: r,
            found: &self.looked,
        };
        let site = match self.blocks.get(r) {
            Some(k) => self.exec.run(
                &k.code,
                &mut Ctx {
                    regs: &mut self.regs,
                    mem,
                    frame: &mut self.frame,
                    ports,
                    writes: None,
                    lookup: Some(&looker),
                },
            ),
            None => 0,
        };
        self.stats.hops += self.frame.head.hops;
        let left = match self.frame.head.last {
            0 => r,
            b => Ref::from_bits(b),
        };
        let (exit, point, thumb) = match self.blocks.get(left) {
            Some(k) => (
                k.exits.get(usize::from(site)).cloned(),
                k.chains.binary_search(&site).ok(),
                k.exit_thumb(site),
            ),
            None => (None, None, false),
        };
        let Some(exit) = exit else {
            // a dead reference: nothing ran
            return Ran {
                counters: [0; NCTR],
                pc: 0,
                thumb: false,
                kind: ExitKind::Variant,
                owed: 0,
            };
        };
        // what the counters come to is kept as it is written: read back from the frame in pairs it would wait for these
        // very writes
        let mut counters = [0; NCTR];
        for (i, ((n, o), ran)) in exit.counts.iter().zip(owed).zip(&mut counters).enumerate() {
            let c = self.frame.head.counter_mut(i);
            *c = c.wrapping_add(n.wrapping_sub(o) as u64);
            *ran = *c;
        }
        self.stats.steps += counters[STEPS];
        if exit.kind == ExitKind::Side {
            self.stats.sides += 1;
        }
        let (pc, thumb) = match exit.pc {
            Some(pc) => {
                if exit.kind == ExitKind::End
                    && let Some(p) = point
                {
                    self.link(left, p, key(pc, thumb), &exit);
                }
                (pc, thumb)
            }
            None => {
                let (pc, thumb) = G::exit(&self.regs);
                if exit.kind == ExitKind::End
                    && let Some(p) = point
                    && self.blocks.get(left).is_some_and(|k| k.dyns.contains(&site))
                {
                    self.link_checked(left, p, pc, thumb, &exit);
                }
                (pc, thumb)
            }
        };
        Ran {
            counters,
            pc,
            thumb,
            kind: exit.kind,
            owed: owed[G::UNIT] as u64,
        }
    }

    /// The link from a chain point leaving with `exit` to block `to` at `entry`, with `checks` (`owed` taken off the
    /// counters).
    fn link_of<'a>(
        &self,
        to: &'a Kept<E::Code>,
        tr: Ref,
        (entry, owed): (u16, [i64; NCTR]),
        from: Ref,
        exit: &ExitSite,
        checks: &'a [KeyCheck],
    ) -> Link<'a, E::Code> {
        Link {
            to: &to.code,
            entry,
            need: u64::try_from(exit.counts[G::UNIT]).unwrap_or(0) + to.need,
            delta: core::array::from_fn(|i| exit.counts[i] - owed[i]),
            generation: self.frame.head.link_gen,
            edge_need: 0,
            token: u64::from(from.slot()),
            target: tr.bits(),
            checks,
            fetched: &[],
            instr: u64::try_from(exit.counts[INSTR]).unwrap_or(0),
        }
    }

    /// Chain point `point` of block `from` linked to the block of key `to`, if it is made, ready and no stop.
    fn link(&mut self, from: Ref, point: usize, to: u32, exit: &ExitSite) {
        if !self.exec_chains || self.stops.contains(&to) {
            return;
        }
        let Some((tr, e)) = self.target(to) else {
            return;
        };
        let owed = self.owed(tr, e);
        let (Some(f), Some(t)) = (self.blocks.get(from), self.blocks.get(tr)) else {
            return;
        };
        if !self.exec.ready(&t.code) {
            return;
        }
        let l = self.link_of(t, tr, (e, owed), from, exit, &[]);
        self.exec.set_link(&f.code, point, 0, Some(l));
        self.stats.links += 1;
    }

    /// Links computed chain point `point` of block `from`, at its next way, to the block at `pc` in state `thumb`,
    /// unless that block is a stop.
    fn link_checked(&mut self, from: Ref, point: usize, pc: u32, thumb: bool, exit: &ExitSite) {
        let to = key(pc, thumb);
        if !self.exec_chains || self.stops.contains(&to) {
            return;
        }
        let Some((tr, e)) = self.target(to) else {
            return;
        };
        let owed = self.owed(tr, e);
        let ways = self.exec_ways;
        let way = match self.blocks.get_mut(from) {
            Some(f) => match f.ways.get_mut(point) {
                Some(w) => {
                    let now = usize::from(*w) % ways;
                    *w = ((now + 1) % ways) as u8;
                    now
                }
                None => return,
            },
            None => return,
        };
        let (Some(f), Some(t)) = (self.blocks.get(from), self.blocks.get(tr)) else {
            return;
        };
        if !self.exec.ready(&t.code) {
            return;
        }
        let checks = [
            KeyCheck {
                field: G::PC,
                mask: u32::MAX,
                value: pc,
                ne: false,
                high: false,
            },
            KeyCheck {
                field: G::THUMB,
                mask: 1,
                value: u32::from(thumb),
                ne: false,
                high: false,
            },
        ];
        let l = self.link_of(t, tr, (e, owed), from, exit, &checks);
        self.exec.set_link(&f.code, point, way, Some(l));
        self.stats.links += 1;
    }

    /// The block and entry a link to key `to` enters: a block's start, else a resume point; never a block unchecked since
    /// the code epoch moved.
    fn target(&self, to: u32) -> Option<(Ref, u16)> {
        let checked = |r: Ref| self.blocks.get(r).is_some_and(|b| b.verified == self.code_epoch);
        if let Some(&s) = self.blocks.slots_of(&to).first() {
            let r = self.blocks.current(s);
            return checked(r).then_some((r, 0));
        }
        self.resume_at.get(&to).copied().filter(|&(r, _)| checked(r))
    }

    /// Sets the stops: waiting loops' heads the interpreter must meet at a step's top. Where they changed, every link
    /// and the jump cache are dropped, and so is a block holding a new stop past its start (it would run through it).
    pub fn set_stops(&mut self, keys: &[u32]) {
        if self.stops.as_slice() == keys {
            return;
        }
        let fresh: Vec<u32> = keys.iter().copied().filter(|k| !self.stops.contains(k)).collect();
        self.stops.clear();
        self.stops.extend_from_slice(keys);
        self.jc.fill((u32::MAX, 0, 0));
        self.frame.head.link_gen += 1;
        for s in fresh {
            let n = self.blocks.remove_where(|k| holds_stop(k.key, &k.spans, s), |k| k.key);
            self.stats.dropped += n as u64;
            self.stats.through_stop += n as u64;
        }
        self.purge_resumes();
    }

    /// The stops' keys.
    #[must_use]
    pub fn stops(&self) -> &[u32] {
        &self.stops
    }

    /// From now on the word the instruction at `pc` loads is asked of the run's devices, or is no more ([`Src::far`]): the
    /// blocks that hold it go, and are made again as they turn hot. A block does what the interpreter does either way.
    pub fn set_far(&mut self, pc: u32, far: bool) {
        match self.far.binary_search(&pc) {
            Err(i) if far => self.far.insert(i, pc),
            Ok(i) if !far => {
                self.far.remove(i);
            }
            _ => return,
        }
        self.invalidate(pc, pc.wrapping_add(1));
    }

    /// Whether the load at `pc` is asked of the run's devices ([`Dispatcher::set_far`]).
    #[must_use]
    pub fn is_far(&self, pc: u32) -> bool {
        self.far.binary_search(&pc).is_ok()
    }

    /// Whether `spans` hold a place that is in one of `then` and the places now, and not in the other.
    fn far_moved(&self, then: &[u32], spans: &[(u32, u32)]) -> bool {
        self.far
            .iter()
            .chain(then)
            .filter(|p| self.is_far(**p) != then.binary_search(p).is_ok())
            .any(|&p| spans.iter().any(|&(lo, hi)| lo <= p && p < hi))
    }

    /// Drops the blocks whose spans meet `[lo, hi)` (their code written) and the refusals; with a block every link and the
    /// jump cache.
    pub fn invalidate(&mut self, lo: u32, hi: u32) {
        self.epoch += 1;
        let n = self
            .blocks
            .remove_where(|k| k.spans.iter().any(|s| s.0 < hi && lo < s.1), |k| k.key);
        self.failed.clear();
        if n != 0 {
            self.jc.fill((u32::MAX, 0, 0));
            self.stats.dropped += n as u64;
            self.frame.head.link_gen += 1;
            self.purge_resumes();
        }
    }

    /// The machine maps the addresses in `gone` elsewhere now, or not at all: their blocks are dropped as a write there
    /// drops them, and every making in flight when it comes back (made for the windows as they were, which its bytes
    /// do not tell).
    pub fn remapped(&mut self, gone: &[(u32, u32)]) {
        for &(lo, hi) in gone {
            self.invalidate(lo, hi);
        }
        if !gone.is_empty() {
            for a in self.away.values_mut() {
                a.flushes = u64::MAX;
            }
        }
    }

    /// Drops every block, with the heat, the refusals and the declines (a load, a reset, a changed view); a making in
    /// flight is dropped when it comes back.
    pub fn flush(&mut self) {
        self.epoch += 1;
        self.jc.fill((u32::MAX, 0, 0));
        self.hc.fill(NO_HEAT);
        self.dc.fill(NO_DECLINE);
        if let Some(l) = self.list.as_deref_mut() {
            l.flushed();
        }
        let n = self.blocks.clear().len();
        self.resume_at.clear();
        self.stats.dropped += n as u64;
        self.stats.flushes += 1;
        self.failed.clear();
        self.frame.head.link_gen += 1;
    }

    /// The spans of the blocks kept since the last call, for the machine to mark as code before they run.
    pub fn take_fresh_spans(&mut self) -> alloc::vec::Drain<'_, (u32, u32)> {
        self.fresh.drain(..)
    }

    /// Every live block's spans handed out again by [`Dispatcher::take_fresh_spans`]: the machine's code pages dropped
    /// their marks whole (a load, a power-on, a carry into another machine) while the blocks stay.
    pub fn remark(&mut self) {
        for b in self.blocks.iter() {
            self.fresh.extend_from_slice(&b.spans);
        }
    }

    /// The blocks the table holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Every live block's key and spans.
    pub fn all_spans(&self) -> impl Iterator<Item = (u32, &[(u32, u32)])> + '_ {
        self.blocks.iter().map(|b| (b.key, b.spans.as_slice()))
    }
}

impl<E: Executor<G>, G: ArmGuest + for<'a> Guest<Ports<'a> = ()>> Dispatcher<E, G> {
    /// One run from block `r` ([`Dispatcher::run_at`]).
    pub fn run(&mut self, r: Ref, mem: &mut [u8], budget: u64) -> Ran {
        self.run_at(r, 0, mem, budget)
    }

    /// One run from block `r`'s entry `e` ([`Dispatcher::run_with`]) of a guest whose blocks reach nothing beside `mem`.
    pub fn run_at(&mut self, r: Ref, e: u16, mem: &mut [u8], budget: u64) -> Ran {
        self.run_with(r, e, mem, &mut (), budget)
    }
}

/// A source that also knows the dispatcher's entries ([`Src::entry`]) and the places that ask the devices
/// ([`Src::far`]).
struct Entries<'a, E: Executor<G>, G: ArmGuest> {
    src: &'a dyn Src,
    dispatcher: &'a Dispatcher<E, G>,
}

impl<E: Executor<G>, G: ArmGuest> Src for Entries<'_, E, G> {
    fn code32(&self, pc: u32) -> u32 {
        self.src.code32(pc)
    }
    fn code16(&self, pc: u32) -> u16 {
        self.src.code16(pc)
    }
    fn window(&self, pc: u32) -> Option<Window> {
        self.src.window(pc)
    }
    fn windows(&self) -> Vec<Window> {
        self.src.windows()
    }
    fn ok(&self, pc: u32) -> bool {
        self.src.ok(pc)
    }
    fn stop(&self, pc: u32, thumb: bool) -> bool {
        self.src.stop(pc, thumb)
    }
    fn literal(&self, a: u32) -> Option<u32> {
        self.src.literal(a)
    }
    fn far(&self, pc: u32) -> bool {
        self.dispatcher.is_far(pc)
    }
    fn entry(&self, pc: u32, thumb: bool) -> bool {
        let k = key(pc, thumb);
        !self.dispatcher.blocks.slots_of(&k).is_empty() || self.dispatcher.awaiting.contains_key(&k)
    }
}

/// Whether a block of `key` over `spans` holds stop `s` anywhere but at its start.
fn holds_stop(key: u32, spans: &[(u32, u32)], s: u32) -> bool {
    let pc = s & !1;
    s != key && spans.iter().any(|&(lo, hi)| lo <= pc && pc < hi)
}

#[cfg(test)]
mod tests;
