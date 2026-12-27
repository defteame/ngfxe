// SPDX-License-Identifier: MPL-2.0

//! **The executor contract**: [`Executor`] and what it works with: the run's context ([`Ctx`]), a port access's answer
//! ([`Access`]), the run loop's lookup ([`Lookup`]), the executor's capabilities ([`Caps`]) and a block made away
//! ([`Job`], [`Made`]).
//!
//! The executors are [`Safe`] (the oracle and the portable fallback: a block lowered once into register-machine
//! operations over the guest's register file, bounds-checked memory and the frame), `ngfxe-xlat-native` and
//! `ngfxe-xlat-wasm`, all lowering the same [`Func`]. A block that disagrees with the safe executor is a lowering's
//! bug; one that agrees with it but not with the interpreter is the front end's (the lockstep tests and the C55x's
//! replay find both).
//!
//! | Part | What |
//! |---|---|
//! | [`abi`] | what a block's native code and its executor agree on: the trampolines' context and safe bodies, the packed answers, a fill's end word, a chain point's exit |
//! | `counted` | an executor that tells how far its tables have grown: [`Counted`], [`Places`] |
//! | `link` | a check on a register, a link and its held form, whether a link holds and whether a run follows it (re-exported here) |
//! | `safe` | the safe executor: [`Code`], the flat form (every value a slot, structured control as jumps, every exit a jump to a shared epilogue), and [`Safe`], which runs it |

pub mod abi;
mod counted;
mod link;
mod safe;

pub use counted::{Counted, Places};
pub use link::{Compare, HeldLink, KeyCheck, LINK_CHECKS, LINK_COMPARES, LINK_FETCHED, Link, LinkHead};
#[cfg(feature = "ops")]
pub use safe::OP_KINDS;
pub use safe::{Code, Safe};

use alloc::vec::Vec;

use crate::field::Field;
use crate::frame::{Frame, Head};
use crate::guest::Guest;
use crate::ir::{Acc, Bin, Func, Inst, Un, Val};
use crate::mem::Mem;
use crate::util::FxMap;

/// What a port access did ([`Guest::port_read`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Refused or held by the bus: nothing happened (no value, no wait, no device touched). The block leaves at the
    /// instruction, and the interpreter meets the fault or the stall there.
    Refused,
    /// Done, at no cost in time.
    Done,
    /// Done with wait states (the guest's ports hand them to its dispatcher): the block leaves after the instruction,
    /// so the waits count in its cycles as the interpreter counts them.
    Waited,
}

impl Access {
    /// The access's code in the IR's `ok` variable: 0 refused, 1 done, 2 done with waits.
    #[must_use]
    pub const fn code(self) -> i64 {
        match self {
            Access::Refused => 0,
            Access::Done => 1,
            Access::Waited => 2,
        }
    }
}

/// What a write's log ([`Ctx::writes`]) holds of address `a` in memory `m`: a window's unit index (`a & mask`, the
/// C55x's data word) or a TLB's virtual address.
#[must_use]
pub const fn written(m: Mem, a: i64) -> u32 {
    match m {
        Mem::Flat { mask, .. } => (a as u64 & mask) as u32,
        Mem::Tlb { .. } => a as u32,
    }
}

/// The step crossed inside a block ([`crate::ir::Inst::Cross`]) before an I/O instruction past the block's first: 1
/// while the budget's counter `now` is below the frame's edge, else [`Guest::cross_past`] (off the hot path).
#[inline]
pub fn cross_in<G: Guest>(frame: &mut Frame<G::Part>, ports: &mut G::Ports<'_>, now: u64, cycles: bool) -> i64 {
    if now < frame.head.edge {
        return 1;
    }
    G::cross_past(frame, ports, now, cycles)
}

/// The run loop's lookup (QEMU's `lookup_tb_ptr`): at a chain point whose ways all hold links of this generation and
/// none holds, the run asks the dispatcher's entry records for the block the state's (pc, key) leads to and runs it
/// next. The dispatcher answers only where it would enter that block itself.
pub trait Lookup<G: Guest> {
    /// The handle ([`Executor::handle`]) of the block to run after the one that left at exit `site` (the frame's
    /// [`Head::last`], or the entered block while that is 0), as `left` says. Once `ready` agrees, the counters, the pc
    /// and the frame are set as a link sets them; `None` changes nothing.
    fn next(
        &self,
        left: Left,
        site: u16,
        regs: &mut G::Regs,
        frame: &mut Frame<G::Part>,
        ready: &mut dyn FnMut(u64) -> bool,
    ) -> Option<u64>;
}

/// How a block left, for the run loop's lookup ([`Lookup::next`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// At a chain point: every way holds a link of this generation, and none of them this state.
    Linked,
    /// At a chain point with a way free: the dispatcher sets a link there, unless the code can't hold it.
    Free,
    /// At an exit that is no chain point.
    Aside,
}

/// What a block runs over.
pub struct Ctx<'a, G: Guest> {
    /// The guest's register file.
    pub regs: &'a mut G::Regs,
    /// The run's memory ([`Guest::MEM`]), at least [`Mem::bytes`] of it.
    pub mem: &'a mut [u8],
    /// The frame.
    pub frame: &'a mut Frame<G::Part>,
    /// What the block's helpers reach: the I/O space ([`Guest::Ports`]).
    pub ports: &'a mut G::Ports<'a>,
    /// When given, every unit the block writes, in order ([`written`]), for the lockstep's memory comparison.
    pub writes: Option<&'a mut Vec<u32>>,
    /// The run loop's lookup ([`Lookup`]), when the dispatcher gives one.
    pub lookup: Option<&'a dyn Lookup<G>>,
}

/// The result of a block's making off the machine's thread ([`Executor::make_away`]).
#[derive(Debug)]
pub enum Made<B> {
    /// The block and the hash of the program bytes it was made from (its content key, checked against the bus's bytes
    /// at its first entry if the code may have changed since).
    Block(alloc::boxed::Box<B>, u64),
    /// Its translation failed, for this reason.
    Failed(&'static str),
    /// Its translation wanted the bundles at these addresses, which the copies did not hold: the dispatcher decodes
    /// them too and makes it again.
    More(Vec<u32>),
    /// Lost: the executor can no longer bring the making back (its worker stopped). The dispatcher forgets it, as
    /// after a front end's loud failure (the C55x's `front::LOUD`), and a later meeting makes the block again.
    Lost,
}

/// A block's making as a job: the front end's work over copies (the registers, the decoded bundles, their program
/// bytes), run wherever its executor runs jobs; it touches nothing of the machine's.
pub type Job<B> = alloc::boxed::Box<dyn FnOnce() -> Made<B> + Send>;

/// A making taken back ([`Executor::made`]): its id, its result and, for a block, its code.
pub type MadeBack<B, C> = (u64, Made<B>, Option<C>);

/// What an executor does for its dispatcher ([`Executor::caps`]): its capabilities and its policy, asked whole, so
/// a wrapper (a box, a test's schedule, a timer) forwards them in one line and overrides a field by name.
///
/// The first five are fixed for the executor's life, so a dispatcher may keep them. The four about makings away are
/// live (the browser's second worker can stop): a dispatcher asks them again at each making.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// Whether it runs a block from a resume point ([`Func::resumes`], the frame's `entry`); else the dispatcher enters
    /// blocks at entry 0 only.
    pub resumes: bool,
    /// Whether its code gains from the clean-up's width rules ([`crate::opt::clean`]: an extension or a mask that
    /// changes nothing made a copy); the dispatcher asks for them only then.
    pub widths: bool,
    /// Whether its code follows links itself ([`Func::chains`], [`Link`]): the dispatcher then sets them
    /// ([`Executor::set_link`]) and reads where a run ended from the frame.
    pub chains: bool,
    /// How many links a chain point holds in its code: the run follows the first that holds, so an exit whose
    /// successor alternates (a routine returning to two callers) is followed both ways.
    pub link_ways: u8,
    /// Its own hot count (`dispatch::DispatchOptions::hot`): blocks are made after this many meetings; `None`: the
    /// machine's count.
    pub hot: Option<u32>,
    /// Whether it makes blocks off the machine's thread ([`Executor::make_away`]): the dispatcher then hands it the
    /// front end's work as well as the compile.
    pub makes_away: bool,
    /// Whether it makes blocks from their copies as data (in another worker, where neither a closure nor a decoded
    /// bundle can go): the dispatcher then hands [`Executor::make_copied`] the copies ([`Guest::Copied`]).
    pub makes_from_copies: bool,
    /// Whether a making away may come back for more bundles ([`Made::More`]). False where a round costs more than it
    /// brings (the browser's second worker, answered only between slices): each making then has one round, its block
    /// ending before a bundle its copies lack.
    pub rounds_away: bool,
    /// Whether the answer to a making away can come while a run goes on. Where answers come only between the runs (a
    /// browser's page without shared memory), a dispatcher hands over all it has to make: a count of makings at once
    /// (its option `makings`) would be all that a run brings.
    pub answers_soon: bool,
    /// How many of a warm start's makings may be in flight before their first meeting (`DispatchOptions::warm_ahead`);
    /// `None`: the option's.
    pub warm_ahead: Option<u32>,
    /// How many runs may go by between two askings for the makings that came back ([`Executor::made`]) in a dispatcher
    /// that asks at a run's top; fixed for the executor's life. 1 where asking costs next to nothing.
    pub ask_every: u32,
}

impl Caps {
    /// An executor that only runs blocks: from their start, no links, no making away, the width rules taken, no hot
    /// count or warm start of its own. Others start from it (the safe executor adds resume points).
    pub const PLAIN: Caps = Caps {
        resumes: false,
        widths: true,
        chains: false,
        link_ways: 1,
        hot: None,
        makes_away: false,
        makes_from_copies: false,
        rounds_away: true,
        answers_soon: true,
        warm_ahead: None,
        ask_every: 1,
    };
}

/// The blocks a dispatcher has made away from the machine's thread at once, at most, as built (its option `makings`).
/// The browser makes the blocks of all of a phone's translators on one worker, in turn: whatever waits there is ahead of
/// the place met most a moment later. Two, a block being made and one behind it, would keep that worker busy; what is
/// more leaves room for the way there and back.
pub const MAKINGS: u32 = 4;

/// The meetings more after which a dispatcher asks again for a block it put off because enough others were being made
/// (its option `makings`).
pub const LATER: u32 = 64;

/// An executor of guest `G`'s blocks: compiles the IR to something it runs, and runs it.
pub trait Executor<G: Guest> {
    /// A compiled block.
    type Code;
    /// What it does for its dispatcher ([`Caps`]); no default, so a wrapper forwards it.
    fn caps(&self) -> Caps;
    /// Compiles `f`.
    fn compile(&mut self, f: &Func) -> Self::Code;
    /// Whether `code` can run now: false while its code is not ready (a native compile on another thread; wasm under
    /// `Waiting::Interpret`), and the dispatcher then declines the block. Always true by default.
    fn ready(&mut self, code: &Self::Code) -> bool {
        let _ = code;
        true
    }
    /// Runs `code` over `ctx`; the exit site it left at.
    fn run(&mut self, code: &Self::Code, ctx: &mut Ctx<'_, G>) -> u16;
    /// Its handle for `code`, kept by the dispatcher's entry records for the run loop's lookup ([`Lookup::next`]):
    /// non-zero; 0 (the default) keeps the lookup away from its blocks.
    fn handle(&self, code: &Self::Code) -> u64 {
        let _ = code;
        0
    }
    /// What it did, as text for the translator's report (the process's work, never state). Nothing by default.
    ///
    /// # Errors
    /// The writer's.
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let _ = out;
        Ok(())
    }
    /// Sets way `way` (below [`Caps::link_ways`]) of chain point `point` (its index in [`Func::chains`]) of `code` to
    /// follow `link`, or none. Nothing by default.
    fn set_link(&mut self, code: &Self::Code, point: usize, way: usize, link: Option<Link<'_, Self::Code>>) {
        let _ = (code, point, way, link);
    }
    /// Runs `job` where it runs its compiles and compiles the block there; the result comes back from
    /// [`Executor::made`] under `id`. Returns whether it took the job (false by default: the dispatcher makes its
    /// blocks itself).
    fn make_away(&mut self, id: u64, job: Job<G::Block>) -> bool {
        let _ = (id, job);
        false
    }
    /// Appends the makings away that came back since the last call: each one's id, result and, for a block, its code.
    /// Nothing by default.
    fn made(&mut self, out: &mut Vec<MadeBack<G::Block, Self::Code>>) {
        let _ = out;
    }
    /// Whether the blocks [`Executor::made`] gives must hold their code from now on (a record of them is kept, a report
    /// shows it). Where not, an executor that keeps their code itself may give them bare ([`Func::bare`]). Nothing by
    /// default: they always hold it.
    fn whole(&mut self, on: bool) {
        let _ = on;
    }
    /// As [`Executor::make_away`], from the making's copies as data, where the executor makes blocks from them
    /// ([`Caps::makes_from_copies`]): whether it took them. `job` is the same making, for one that compares the two. No by
    /// default.
    fn make_copied(&mut self, id: u64, copied: &G::Copied, job: &dyn Fn() -> Made<G::Block>) -> bool {
        let _ = (id, copied, job);
        false
    }
    /// Its makings and compiles in flight: handed off and not done yet (a block's code not ready, a making not back).
    /// None by default.
    fn in_flight(&self) -> usize {
        0
    }
    /// Waits up to `budget_us` microseconds for one in flight to be done, where it can wait (the desktop's compiler
    /// threads; the browser's answers come between the worker's turns, so there it only takes in what is done), then
    /// takes in every one done; the makings among them wait for [`Executor::made`]. Returns how many are still in
    /// flight ([`Executor::in_flight`]). Waits for nothing by default.
    fn settle(&mut self, budget_us: u64) -> usize {
        let _ = budget_us;
        self.in_flight()
    }
}

/// The reason a dispatcher counts for a [`Made::Lost`] (the ARM's).
pub const AGAIN: &str = "making lost on its worker; made again";

/// An executor chosen at run time, behind a box.
impl<G: Guest, E: Executor<G> + ?Sized> Executor<G> for alloc::boxed::Box<E> {
    type Code = E::Code;
    fn caps(&self) -> Caps {
        (**self).caps()
    }
    fn compile(&mut self, f: &Func) -> E::Code {
        (**self).compile(f)
    }
    fn ready(&mut self, code: &E::Code) -> bool {
        (**self).ready(code)
    }
    fn run(&mut self, code: &E::Code, ctx: &mut Ctx<'_, G>) -> u16 {
        (**self).run(code, ctx)
    }
    fn handle(&self, code: &E::Code) -> u64 {
        (**self).handle(code)
    }
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        (**self).report(out)
    }
    fn set_link(&mut self, code: &E::Code, point: usize, way: usize, link: Option<Link<'_, E::Code>>) {
        (**self).set_link(code, point, way, link);
    }
    fn make_away(&mut self, id: u64, job: Job<G::Block>) -> bool {
        (**self).make_away(id, job)
    }
    fn made(&mut self, out: &mut Vec<MadeBack<G::Block, E::Code>>) {
        (**self).made(out);
    }
    fn whole(&mut self, on: bool) {
        (**self).whole(on);
    }
    fn make_copied(&mut self, id: u64, copied: &G::Copied, job: &dyn Fn() -> Made<G::Block>) -> bool {
        (**self).make_copied(id, copied, job)
    }
    fn in_flight(&self) -> usize {
        (**self).in_flight()
    }
    fn settle(&mut self, budget_us: u64) -> usize {
        (**self).settle(budget_us)
    }
}
