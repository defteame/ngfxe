// SPDX-License-Identifier: MPL-2.0

//! **The dispatcher**: the MCU's blocks by pc and state ([`key`]), made at the hot count here or away from their
//! [`crate::copies`], run within a budget of steps, and dropped when their code is written.
//!
//! **Chaining**: a static exit links to the block at its target. A computed exit (`BX`, `POP {pc}`, `MOV pc`,
//! `LDR pc`, `ADD pc`) is a chain point whose ways check the exit pc and state in turn; where none holds, the run
//! loop's lookup reads the jump cache. **No link and no lookup leads into a stop** ([`Dispatcher::set_stops`]).
//!
//! **Exact**: the dispatcher decides which steps run translated, never what a step does. Every block is exact at every
//! exit, and a block made from copies is checked against the code as it stands when it comes back ([`Copies::hash`]).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::Cell;

use ngfxe_xlat::blocks::{Blocks, Ref};
use ngfxe_xlat::build::{ExitKind, ExitSite};
use ngfxe_xlat::exec::{AGAIN, Ctx, Executor, KeyCheck, Link, Lookup, Made, MadeBack};
use ngfxe_xlat::frame::Frame;
use ngfxe_xlat::frame::{INSTR, NCTR, STEPS};
use ngfxe_xlat::guest::Block as _;
use ngfxe_xlat::util::FxMap;

use crate::copies::{Copied, Copier, Copies};
use crate::front::{Block, FrontOptions, ResumeSite, Src, make_with};
use crate::guest::{Arm7, Regs};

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

/// The jump cache's slot of key `k`.
#[inline]
const fn jc_slot(k: u32) -> usize {
    ((k.wrapping_mul(0x9E37_79B1)) >> (32 - JC_BITS)) as usize
}

/// The dispatcher's options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DispatchOptions {
    /// The meetings of a key before its block is made (64 made three times the blocks for no gain).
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
}

impl<C> Kept<C> {
    /// The state its static exit at `site` leaves in ([`Block::exit_thumb`]'s rule).
    fn exit_thumb(&self, site: u16) -> bool {
        crate::front::exit_thumb(self.thumb, &self.flips, site)
    }
}

/// A making away in flight.
struct Away {
    key: u32,
    /// The flushes before it ([`Dispatcher::flush`]: a block made before one is never kept).
    flushes: u64,
    rounds: u8,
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
}

/// What the dispatcher holds at a key ([`Dispatcher::probe`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// A block ready to run, at its start (0) or at one of its resume points (`n`: its `n`-th).
    Ready(Ref, u16),
    /// A block whose code is not ready yet, or a making in flight.
    Busy,
    /// Nothing: its meetings count toward the hot count ([`Dispatcher::meet`]).
    Cold,
}

impl Probe {
    /// The block ready to run, if one is.
    #[must_use]
    pub const fn ready(self) -> Option<(Ref, u16)> {
        match self {
            Probe::Ready(r, e) => Some((r, e)),
            Probe::Busy | Probe::Cold => None,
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
    /// The straight-line steps of the resume point the run entered at (0 at a block's start): the frame's step counter
    /// runs this far ahead of the run's own steps.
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

impl<C> Lookup<Arm7> for Looker<'_, C> {
    fn next(
        &self,
        site: u16,
        regs: &mut Regs,
        frame: &mut Frame<()>,
        ready: &mut dyn FnMut(u64) -> bool,
    ) -> Option<u64> {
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
        let counter = frame.head.counters[STEPS].wrapping_add(ex.counts[STEPS] as u64);
        if counter >= frame.head.budget {
            return None;
        }
        let (pc, thumb) = match ex.pc {
            Some(pc) => (pc, v.exit_thumb(site)),
            None => (regs.pc, regs.thumb),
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
        regs.pc = pc;
        regs.thumb = thumb;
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

/// The dispatcher over executor `E`.
pub struct Dispatcher<E: Executor<Arm7>> {
    /// The executor.
    pub exec: E,
    /// Its options.
    pub opts: DispatchOptions,
    blocks: Blocks<u32, Kept<E::Code>>,
    /// The heat of keys with no block: direct-mapped, tagged by key.
    hc: Box<[(u32, u32)]>,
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
    /// Keys inside live blocks' code, with each one's block and entry ([`DispatchOptions::resumes`]).
    resume_at: FxMap<u32, (Ref, u16)>,
    /// The invalidations so far.
    epoch: u64,
    /// The frame.
    pub frame: Box<Frame<()>>,
    /// The register file (its soft TLB inside).
    pub regs: Box<Regs>,
    /// The counts.
    pub stats: Stats,
    /// The run loop's lookups answered.
    looked: Cell<u64>,
    /// Why the blocks made ended: each reason, the blocks it ended (diagnostics).
    pub ends: FxMap<&'static str, u64>,
    /// The makings back from away, a buffer.
    back: Vec<MadeBack<Block, E::Code>>,
    /// Spans of blocks kept since [`Dispatcher::take_fresh_spans`].
    fresh: Vec<(u32, u32)>,
    /// The decline table ([`DispatchOptions::decline`]): direct-mapped, tagged by key.
    dc: Box<[Decline]>,
    /// The executor follows links in its code ([`Caps::chains`](ngfxe_xlat::exec::Caps::chains); fixed for its life).
    exec_chains: bool,
    /// The links a chain point holds in the executor's code ([`Caps::link_ways`](ngfxe_xlat::exec::Caps::link_ways));
    /// at least one, fixed for its life.
    exec_ways: usize,
}

impl<E: Executor<Arm7>> Dispatcher<E> {
    /// A dispatcher over `exec`.
    pub fn new(exec: E, mut opts: DispatchOptions) -> Dispatcher<E> {
        let caps = exec.caps();
        // resume points only for an executor that runs a block from them
        opts.resumes &= caps.resumes;
        let mut frame: Box<Frame<()>> = Frame::new();
        frame.head.link_gen = 1;
        Dispatcher {
            exec,
            opts,
            blocks: Blocks::new(),
            hc: alloc::vec![(u32::MAX, 0); 1 << HC_BITS].into_boxed_slice(),
            failed: FxMap::default(),
            away: FxMap::default(),
            awaiting: FxMap::default(),
            next_id: 1,
            jc: alloc::vec![(u32::MAX, 0, 0); 1 << JC_BITS].into_boxed_slice(),
            stops: Vec::new(),
            resume_at: FxMap::default(),
            epoch: 0,
            frame,
            regs: Regs::boxed(),
            stats: Stats::default(),
            looked: Cell::new(0),
            ends: FxMap::default(),
            back: Vec::new(),
            fresh: Vec::new(),
            dc: alloc::vec![NO_DECLINE; 1 << DC_BITS].into_boxed_slice(),
            exec_chains: caps.chains,
            exec_ways: usize::from(caps.link_ways).max(1),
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
            Probe::Ready(..) => None,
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
            let ready = self.blocks.get(r).is_some_and(|b| self.exec.ready(&b.code));
            if !ready {
                return Probe::Busy;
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
        Probe::Cold
    }

    /// Counts a meeting of a key the heat already counts and returns `true` if it stays short of the hot count (the
    /// machine's cheapest test at a step's top); `false`, nothing counted, otherwise. A nonzero count in the key's slot
    /// means no block and no making in flight.
    #[inline]
    pub fn cold_meet(&mut self, pc: u32, thumb: bool) -> bool {
        let k = key(pc, thumb);
        let hot = self.opts.hot;
        let hs = &mut self.hc[hc_slot(k)];
        if hs.0 == k && hs.1 != 0 && hs.1 + 1 < hot {
            hs.1 += 1;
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

    /// Counts a meeting of a cold key ([`Probe::Cold`]); `true` at the hot count, when [`Dispatcher::make_hot`] follows.
    pub fn meet(&mut self, pc: u32, thumb: bool) -> bool {
        let k = key(pc, thumb);
        let hs = &mut self.hc[hc_slot(k)];
        if hs.0 != k {
            *hs = (k, 0);
        }
        hs.1 += 1;
        if hs.1 < self.opts.hot {
            return false;
        }
        hs.1 = 0;
        true
    }

    /// Makes the block of a key just hot, here or away; none where its making failed before or one is in flight.
    pub fn make_hot(&mut self, pc: u32, thumb: bool, src: &dyn Copier) -> Option<Ref> {
        let k = key(pc, thumb);
        if self.failed.contains_key(&k) || self.awaiting.contains_key(&k) {
            return None;
        }
        if self.exec.caps().makes_away {
            // with resume points, a key just past one in the making (same state, within its copies' bytes) likely
            // lies in that block: it waits half a hot count, then enters it at a resume point or is made
            if self.opts.resumes
                && self
                    .awaiting
                    .keys()
                    .any(|&a| a & 1 == k & 1 && k > a && k - a < crate::copies::COPIED)
            {
                self.hc[hc_slot(k)] = (k, self.opts.hot / 2);
                self.stats.deferred += 1;
                return None;
            }
            let mut copies = Copies::take(src, pc);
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
            return self.hand_away(k, pc, thumb, copies, 0, src);
        }
        self.make_here(k, pc, thumb, src)
    }

    /// Makes key `k`'s block on the machine's thread; ready or not.
    fn make_here(&mut self, k: u32, pc: u32, thumb: bool, src: &dyn Src) -> Option<Ref> {
        let opts = self.make_opts();
        let made = {
            let with = Entries {
                src,
                dispatcher: &*self,
            };
            make_with(&with, pc, thumb, &opts)
        };
        match made {
            Ok(b) => {
                let code = self.exec.compile(b.func());
                let r = self.keep(k, b, code);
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
    fn hand_away(&mut self, k: u32, pc: u32, thumb: bool, copies: Copies, rounds: u8, src: &dyn Copier) -> Option<Ref> {
        let caps = self.exec.caps();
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
            let job = making.clone();
            self.exec.make_copied(id, making, Box::new(move || job.make()))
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
            },
        );
        self.awaiting.insert(k, id);
        None
    }

    /// Takes the makings that came back (at each run's top): a block is kept unless its code changed since its copies
    /// (checked by content: its pages were not marked as code while it was away).
    pub fn collect(&mut self, src: &dyn Copier) {
        if self.away.is_empty() {
            return;
        }
        let mut back = core::mem::take(&mut self.back);
        self.exec.made(&mut back);
        for (id, made, code) in back.drain(..) {
            let Some(a) = self.away.remove(&id) else { continue };
            self.awaiting.remove(&a.key);
            let (pc, thumb) = (a.key & !1, a.key & 1 != 0);
            match made {
                Made::Block(b, hash) => {
                    // its code as it stands: a page not marked yet takes writes the epoch never hears of
                    if a.flushes != self.stats.flushes || Copies::hash(&b.spans, src) != hash {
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
                    self.keep(a.key, *b, code);
                }
                Made::More(addrs) => {
                    if a.rounds + 1 >= MAX_ROUNDS {
                        let _ = self.make_here(a.key, pc, thumb, src);
                    } else {
                        self.stats.rounds += 1;
                        let mut c = Copies::take(src, pc);
                        c.add(src, &addrs);
                        let _ = self.hand_away(a.key, pc, thumb, c, a.rounds + 1, src);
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

    fn keep(&mut self, k: u32, mut b: Block, code: E::Code) -> Ref {
        *self.ends.entry(b.why).or_insert(0) += 1;
        self.stats.made += 1;
        self.stats.insns += u64::from(b.len);
        self.stats.ir += b.func.size() as u64;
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
                    if hs.0 == rk {
                        *hs = (u32::MAX, 0);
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

    /// The steps block `r` needs to be entered (`u64::MAX` for none).
    #[must_use]
    pub fn need(&self, r: Ref) -> u64 {
        self.blocks.get(r).map_or(u64::MAX, |b| b.need)
    }

    /// The spans of block `r` (its code and literals).
    #[must_use]
    pub fn spans(&self, r: Ref) -> &[(u32, u32)] {
        self.blocks.get(r).map_or(&[], |b| &b.spans)
    }

    /// One run from block `r` within `budget` steps over `mem` (the arena): the exit applied, its successor linked.
    pub fn run(&mut self, r: Ref, mem: &mut [u8], budget: u64) -> Ran {
        self.run_at(r, 0, mem, budget)
    }

    /// One run from block `r`'s entry `e` (0 its start, `n` its `n`-th resume point). The frame's counters start at 0,
    /// so a run from a resume point also counts the point's straight-line part: its budget is raised by that part and
    /// its counters lose it at the end ([`Ran::owed`]). Starting them below 0 instead fails on an executor that does not
    /// keep the counters in the frame.
    pub fn run_at(&mut self, r: Ref, e: u16, mem: &mut [u8], budget: u64) -> Ran {
        let owed = self.owed(r, e);
        if e != 0 {
            self.stats.resumed += 1;
        }
        self.frame
            .head
            .start_run(budget.wrapping_add(owed[STEPS] as u64), u64::MAX, u64::from(e));
        self.stats.runs += 1;
        let mut ports = ();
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
                    ports: &mut ports,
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
        for (i, (n, o)) in exit.counts.iter().zip(owed).enumerate() {
            let c = self.frame.head.counter_mut(i);
            *c = c.wrapping_add(n.wrapping_sub(o) as u64);
        }
        let counters: [u64; NCTR] = core::array::from_fn(|i| self.frame.head.counter(i));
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
                let (pc, thumb) = (self.regs.pc, self.regs.thumb);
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
            owed: owed[STEPS] as u64,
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
            need: u64::try_from(exit.counts[STEPS]).unwrap_or(0) + to.need,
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
                field: crate::guest::PC,
                mask: u32::MAX,
                value: pc,
                ne: false,
            },
            KeyCheck {
                field: crate::guest::THUMB,
                mask: 1,
                value: u32::from(thumb),
                ne: false,
            },
        ];
        let l = self.link_of(t, tr, (e, owed), from, exit, &checks);
        self.exec.set_link(&f.code, point, way, Some(l));
        self.stats.links += 1;
    }

    /// The block and entry a link to key `to` enters: a block's start, else a resume point.
    fn target(&self, to: u32) -> Option<(Ref, u16)> {
        if let Some(&s) = self.blocks.slots_of(&to).first() {
            return Some((self.blocks.current(s), 0));
        }
        self.resume_at
            .get(&to)
            .copied()
            .filter(|(r, _)| self.blocks.get(*r).is_some())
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

    /// Drops the blocks whose spans meet `[lo, hi)` (their code written), every link, the jump cache and the refusals.
    pub fn invalidate(&mut self, lo: u32, hi: u32) {
        self.epoch += 1;
        let n = self
            .blocks
            .remove_where(|k| k.spans.iter().any(|s| s.0 < hi && lo < s.1), |k| k.key);
        self.jc.fill((u32::MAX, 0, 0));
        self.failed.clear();
        if n != 0 {
            self.stats.dropped += n as u64;
            self.frame.head.link_gen += 1;
            self.purge_resumes();
        }
    }

    /// Drops every block, with the heat, the refusals and the declines (a load, a reset, a changed view); a making in
    /// flight is dropped when it comes back.
    pub fn flush(&mut self) {
        self.epoch += 1;
        self.jc.fill((u32::MAX, 0, 0));
        self.hc.fill((u32::MAX, 0));
        self.dc.fill(NO_DECLINE);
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

/// A source that also knows the dispatcher's entries ([`Src::entry`]).
struct Entries<'a, E: Executor<Arm7>> {
    src: &'a dyn Src,
    dispatcher: &'a Dispatcher<E>,
}

impl<E: Executor<Arm7>> Src for Entries<'_, E> {
    fn code32(&self, pc: u32) -> u32 {
        self.src.code32(pc)
    }
    fn code16(&self, pc: u32) -> u16 {
        self.src.code16(pc)
    }
    fn window(&self, pc: u32) -> Option<crate::front::Window> {
        self.src.window(pc)
    }
    fn windows(&self) -> Vec<crate::front::Window> {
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
