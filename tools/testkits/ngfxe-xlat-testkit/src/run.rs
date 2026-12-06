// SPDX-License-Identifier: MPL-2.0

//! **The toy guest's run loop**: a dispatcher of the plainest kind, over any guest and executor — the interpreter its
//! reference and its fallback, blocks found by their code identity in the engine's block table ([`Blocks`]: a physical
//! address, the guest pc a block begins at telling its variants apart), made on first sight by the guest's front end
//! ([`Core::make`]), entered only with room in the budget for their static steps, linked to their successors in the
//! executor's code ([`Executor::set_link`]) and run there until the budget, a side exit or an unlinked end —
//! **invalidation by generation**: a block whose code changed is dropped (its slot's generation moves, its references
//! die), and any change to what a link assumed (a block dropped, the guest's address translation changed) moves the
//! frame's links' generation, so no executor follows a link set before; a block keyed by its physical address survives
//! a change of the translation and is found again.
//!
//! What a guest supplies ([`Core`]): where its core stands as a code identity (`None` where no block may begin: an
//! interrupt to take, a fetch that faults, a core halted), a block made from there, one step of its interpreter, the
//! parts a run reads and writes, what changed since it was last asked, and the counts a run made. No product guest
//! runs in it: each front end owns its dispatcher (`ngfxe-xlat-c55x`'s and `ngfxe-xlat-arm`'s `dispatch`), built on
//! what the engine gives every guest — the block table with its generations, a link and its held form, the run loop's
//! lookup, a making and its job.
//!
//! **Exact**: a block runs only where it was made to begin and within the budget; its exits write what the
//! interpreter's steps would have (the IR's semantics); a side exit leaves the instruction it stands at to the
//! interpreter, as the state found it. The ARM-shaped toy guest's check holds this loop and every executor to the
//! interpreter ([`crate::toy`]).

use alloc::vec::Vec;

use ngfxe_xlat::blocks::{Blocks, Ref};
use ngfxe_xlat::build::{ExitKind, ExitSite};
use ngfxe_xlat::exec::{Ctx, Executor, Link};
use ngfxe_xlat::frame::{Frame, INSTR, NCTR, STEPS};
use ngfxe_xlat::guest::{Block as _, Guest};

/// **A code identity** ([`Core::identity`]): where a block begins — the physical address its code lies at (the
/// table's key: a block survives a change of the guest's address translation) and the guest pc it begins at (its
/// variant: the same code at another address is another block, its exits' pcs its own).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    /// The physical address.
    pub at: u32,
    /// The guest pc.
    pub pc: u32,
}

/// **What the run loop asks of a guest's core**.
pub trait Core<G: Guest> {
    /// The code identity where the core stands now — a block may begin there — or `None` (the interpreter steps: an
    /// interrupt to take, a fetch that faults, a core halted).
    fn identity(&mut self) -> Option<Identity>;

    /// The physical address guest pc `pc` lies at now (a static exit's successor), or `None`.
    fn at_of(&mut self, pc: u32) -> Option<u32>;

    /// The block the guest's front end makes at `id` ([`Block::exits`](ngfxe_xlat::guest::Block::exits), its span `[lo,
    /// hi)` of physical addresses), or why none.
    ///
    /// # Errors
    /// Why no block begins there (the interpreter steps).
    fn make(&mut self, id: Identity) -> Result<(G::Block, (u32, u32)), &'static str>;

    /// One step of the interpreter (the reference).
    fn step(&mut self);

    /// The physical ranges `[lo, hi)` whose code changed since the last call (their blocks dropped), appended to `out`;
    /// whether what a link assumes changed besides (the guest's address translation: every link's generation moves).
    fn changed(&mut self, out: &mut Vec<(u32, u32)>) -> bool;

    /// The register file, the memory and the ports a run reads and writes.
    fn parts(&mut self) -> (&mut G::Regs, &mut [u8], &mut G::Ports<'_>);

    /// A run's counters ([`ngfxe_xlat::frame::Head::counters`], the exit's own part included): the core takes
    /// them as its own (its clock, its counts).
    fn ran(&mut self, counters: &[u64; NCTR]);
}

/// **A block as the run loop keeps it**: its code, its identity and span, its exits and chain points, the steps it
/// needs to be entered.
struct Kept<C> {
    code: C,
    id: Identity,
    span: (u32, u32),
    exits: Vec<ExitSite>,
    chains: Vec<u16>,
    need: u64,
}

/// What the run loop did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunStats {
    /// Blocks made.
    pub made: u64,
    /// Blocks entered by the loop.
    pub runs: u64,
    /// Links followed in the blocks' code.
    pub hops: u64,
    /// Links set in the code.
    pub links: u64,
    /// Steps the blocks ran.
    pub steps: u64,
    /// Steps the interpreter ran.
    pub interpreted: u64,
    /// Side exits (a guard, a memory access's miss): the instruction left to the interpreter.
    pub sides: u64,
    /// Blocks dropped because their code changed.
    pub dropped: u64,
    /// Times every link's generation moved.
    pub generations: u64,
    /// Identities whose making failed.
    pub failed: u64,
}

/// **The run loop** of guest `G`'s blocks over executor `E`.
pub struct Runner<G: Guest, E: Executor<G>> {
    /// The executor.
    pub exec: E,
    blocks: Blocks<u32, Kept<E::Code>>,
    /// The identities whose making failed (the interpreter steps there; forgotten when their code changes).
    failed: Vec<Identity>,
    frame: alloc::boxed::Box<Frame<G::Part>>,
    /// The counts.
    pub stats: RunStats,
    changed: Vec<(u32, u32)>,
    /// The executor follows links in its code ([`Caps::chains`](ngfxe_xlat::exec::Caps::chains)): fixed for its life,
    /// kept from the making.
    chains: bool,
}

impl<G: Guest, E: Executor<G>> Runner<G, E>
where
    G::Part: Default,
{
    /// A run loop over `exec`.
    pub fn new(exec: E) -> Runner<G, E> {
        let mut frame = Frame::new();
        frame.head.link_gen = 1;
        Runner {
            chains: exec.caps().chains,
            exec,
            blocks: Blocks::new(),
            failed: Vec::new(),
            frame,
            stats: RunStats::default(),
            changed: Vec::new(),
        }
    }
}

impl<G: Guest, E: Executor<G>> Runner<G, E> {
    /// What changed since the last run: the blocks over a changed range dropped, the links' generation moved where one
    /// was or the guest's translation changed.
    fn sync(&mut self, core: &mut impl Core<G>) {
        self.changed.clear();
        let mut moved = core.changed(&mut self.changed);
        if !self.changed.is_empty() {
            let ranges = &self.changed;
            let meets = |s: (u32, u32)| ranges.iter().any(|&(lo, hi)| s.0 < hi && lo < s.1);
            let n = self.blocks.remove_where(|k| meets(k.span), |k| k.id.at);
            self.failed.retain(|f| !meets((f.at, f.at.saturating_add(1))));
            self.stats.dropped += n as u64;
            moved |= n != 0;
        }
        if moved {
            self.frame.head.link_gen += 1;
            self.stats.generations += 1;
        }
    }

    /// The block for identity `id`: found, or made and compiled; `None` where its making failed.
    fn block(&mut self, core: &mut impl Core<G>, id: Identity) -> Option<Ref> {
        for &s in self.blocks.slots_of(&id.at) {
            if self.blocks.at(s).is_some_and(|k| k.id == id) {
                return Some(self.blocks.current(s));
            }
        }
        if self.failed.contains(&id) {
            return None;
        }
        match core.make(id) {
            Ok((b, span)) => {
                let f = b.func();
                let code = self.exec.compile(f);
                self.stats.made += 1;
                let k = Kept {
                    code,
                    id,
                    span,
                    exits: b.exits().to_vec(),
                    chains: f.chains.clone(),
                    need: b.need(),
                };
                Some(self.blocks.insert(id.at, k))
            }
            Err(_) => {
                self.failed.push(id);
                self.stats.failed += 1;
                None
            }
        }
    }

    /// **Runs the core `steps` steps**: a block wherever one may begin and the budget holds it, its links
    /// followed in the code; the interpreter elsewhere. The steps run.
    pub fn run(&mut self, core: &mut impl Core<G>, steps: u64) -> u64 {
        let mut left = steps;
        while left > 0 {
            self.sync(core);
            let r = match core.identity() {
                Some(id) => self.block(core, id),
                None => None,
            };
            let enter = r.is_some_and(|r| {
                self.blocks
                    .get(r)
                    .is_some_and(|k| k.need <= left && self.exec.ready(&k.code))
            });
            match r {
                Some(r) if enter => {
                    let ran = self.run_block(core, r, left);
                    left -= ran.min(left);
                }
                _ => {
                    core.step();
                    self.stats.interpreted += 1;
                    left -= 1;
                }
            }
        }
        steps - left
    }

    /// One run from block `r` within `budget` steps: the block, and its successors through the links in its code; the
    /// exit the run left at applied (its counts, its pc), the counts handed to the core, a side exit's instruction
    /// interpreted, the end's successor linked. The steps run.
    fn run_block(&mut self, core: &mut impl Core<G>, r: Ref, budget: u64) -> u64 {
        self.frame.head.start_run(budget, u64::MAX, 0);
        self.stats.runs += 1;
        let Some(k) = self.blocks.get(r) else { return 0 };
        let (regs, mem, ports) = core.parts();
        let site = self.exec.run(
            &k.code,
            &mut Ctx {
                regs,
                mem,
                frame: &mut self.frame,
                ports,
                writes: None,
                lookup: None,
            },
        );
        self.stats.hops += self.frame.head.hops;
        // the block that left: the last a link led to, else the one entered
        let left = match self.frame.head.last {
            0 => r,
            b => Ref::from_bits(b),
        };
        let Some(k) = self.blocks.get(left) else { return 0 };
        let Some(exit) = k.exits.get(usize::from(site)).cloned() else {
            return 0;
        };
        let point = k.chains.binary_search(&site).ok();
        // the exit's own part: its counts, its pc
        for i in 0..NCTR {
            let c = self.frame.head.counter_mut(i);
            *c = c.wrapping_add(exit.counts[i] as u64);
        }
        if let Some(pc) = exit.pc {
            let (regs, _, _) = core.parts();
            G::set(regs, &mut self.frame, G::PC, i64::from(pc));
        }
        let counters: [u64; NCTR] = core::array::from_fn(|i| self.frame.head.counter(i));
        core.ran(&counters);
        let mut ran = counters[STEPS];
        self.stats.steps += ran;
        match exit.kind {
            // the instruction the exit stands at: the interpreter's
            ExitKind::Side if ran < budget => {
                core.step();
                self.stats.interpreted += 1;
                self.stats.sides += 1;
                ran += 1;
            }
            // an end whose successor is known: linked in the code, for the next run
            ExitKind::End => {
                if let (Some(p), Some(pc)) = (point, exit.pc) {
                    self.link(core, left, p, pc, &exit);
                }
            }
            _ => {}
        }
        ran
    }

    /// Chain point `point` of block `from` (its exit `exit`, to `pc`) linked to the block that begins at `pc` now,
    /// made if need be: the link the executor follows in the code while the frame's generation is this one.
    fn link(&mut self, core: &mut impl Core<G>, from: Ref, point: usize, pc: u32, exit: &ExitSite) {
        if !self.chains {
            return;
        }
        let Some(at) = core.at_of(pc) else { return };
        let Some(to) = self.block(core, Identity { at, pc }) else {
            return;
        };
        let (Some(f), Some(t)) = (self.blocks.get(from), self.blocks.get(to)) else {
            return;
        };
        if !self.exec.ready(&t.code) {
            return;
        }
        let l = Link {
            to: &t.code,
            entry: 0,
            need: u64::try_from(exit.counts[STEPS]).unwrap_or(0) + t.need,
            delta: exit.counts,
            generation: self.frame.head.link_gen,
            edge_need: 0,
            token: u64::from(from.slot()),
            target: to.bits(),
            checks: &[],
            fetched: &[],
            instr: u64::try_from(exit.counts[INSTR]).unwrap_or(0),
        };
        self.exec.set_link(&f.code, point, 0, Some(l));
        self.stats.links += 1;
    }

    /// The blocks the table holds.
    #[must_use]
    pub fn blocks(&self) -> usize {
        self.blocks.len()
    }
}
