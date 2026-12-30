// SPDX-License-Identifier: MPL-2.0

//! **The guest ABI**: what the engine and its executors know of the code they translate. The rest belongs to the
//! guest's front end and dispatcher (`ngfxe-xlat-c55x` for the Lead3, `ngfxe-xlat-arm` for the UPP MCU's ARM7TDMI).
//!
//! | Part | What | The C55x's | The ARM's |
//! |---|---|---|---|
//! | [`Guest::Regs`], [`Guest::FIELDS`] | **the context layout**: the register file a block's fields live in, each field's name, width, place (the register file or the frame) and offset | `ngfxe_cpu_c55x::regs::Regs`, 90 fields | `guest::Regs` (mGBA's registers, the soft TLB inside), 32 fields |
//! | [`Guest::Part`] | the frame's guest part, after the engine's [`Head`](crate::frame::Head) | the cache mirror, the attributes, the step crossing's clock | none |
//! | [`Guest::PC`], [`Guest::BUDGET`], [`Guest::COUNTERS`], [`Guest::AGES`] | the fields the engine writes or checks itself: an exit's pc, the budget, the six counters, the ages a link's check reads as the run makes them | PC; the frame's; BRC0, BRC1, MPNMC's ages | a computed exit's pc; the frame's; none |
//! | [`Guest::MEM`] | **the memory lowering** ([`Mem`]): a window, or a soft TLB with its slow-path exit | the internal RAM's window of data words | a soft TLB over the MCU's arena |
//! | [`Guest::ATTR`], [`Guest::MIRROR`] | the attribute table ([`Inst::Attr`](crate::ir::Inst::Attr)) and the fetch mirror ([`Inst::Fetched`](crate::ir::Inst::Fetched)) in the guest part | 2,048 granules; 256 instruction-cache blocks | none |
//! | the helpers | what a block calls out of line: the I/O space, a far read, a fetch's fill, the step crossed | the bus's ports, its `cross_step` | none |
//! | [`Guest::Block`], [`Guest::Copied`] | what the front end makes, and a making's copies as data (the browser's maker, the wire's [`Guest::TAG`]) | `front::Block`, `wire::Copied` | `front::Block`, `copies::Copied` |
//!
//! Each guest crate also names its own parts alike:
//!
//! | Part | The C55x's | The ARM's |
//! |---|---|---|
//! | the front end: a block made, or why not ([`Translated`](crate::build::Translated)) | `front::translate` | `front::make_with` (`front::make`: the default options) |
//! | how a block is made | `front::FrontOptions` | `front::FrontOptions` |
//! | a block's resume point | `front::ResumeSite` | `front::ResumeSite` |
//! | the dispatcher: blocks found, made, run and linked | `dispatch::Dispatcher` | `dispatch::Dispatcher` |
//! | how the dispatcher works | `dispatch::DispatchOptions` | `dispatch::DispatchOptions` |
//!
//! **Precise side exits** are the IR's: every exit leaves through the block's epilogue with the state as its site
//! records it ([`crate::build::ExitSite`]), a memory miss included ([`crate::ir::Acc::miss`]).
//!
//! The executors are generic over `G: Guest`, monomorphic per guest, so a guest's constants are compiled into its
//! blocks' code.
//!
//! **Optional services** a guest may leave out: the attribute table ([`Guest::ATTR`],
//! [`Inst::Attr`](crate::ir::Inst::Attr)), the fetch mirror and a fetch's fill ([`Guest::MIRROR`], [`Guest::fill`];
//! `Inst::Fetched`, `Inst::Fill`), port reads and writes and a far read ([`Guest::port_read`], [`Guest::port_write`],
//! [`Guest::far_read`]), the step crossed in a run ([`Guest::cross_past`], [`Guest::cross`]; `Inst::Cross`), the
//! ages ([`Guest::AGES`]) and, with the feature `copr`, a coprocessor's operation (`Guest::copr`, `Guest::COPR`;
//! `Inst::Copr`). One left out is refused or empty ([`Table::NONE`], no ages, the helpers' defaults). The C55x uses
//! them all (the coprocessor where its bus carries one); the ARM and the toy guest use none (the ARM's
//! I/O leaves the block through its soft TLB's slow path).

use crate::build::ExitSite;
use crate::exec::{Access, Compare, HeldLink, KeyCheck};
use crate::field::{Field, FieldInfo};
use crate::frame::Frame;
use crate::ir::Func;
use crate::mem::{Mem, TlbEntry};

/// A guest's tag: the number every wire message ([`crate::wire`]) carries after the format's version, and a name for
/// reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    /// The number.
    pub id: u8,
    /// The name.
    pub name: &'static str,
}

/// A table of the frame's guest part ([`Guest::ATTR`], [`Guest::MIRROR`]): its offset in the part, and how many
/// entries it holds (a power of two: an index is masked to it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    /// Its offset in [`Guest::Part`].
    pub offset: usize,
    /// Its entries (bytes for [`Guest::ATTR`], 32-bit words for [`Guest::MIRROR`]); 0: none.
    pub len: usize,
}

impl Table {
    /// No table.
    pub const NONE: Table = Table { offset: 0, len: 0 };
}

/// What a guest's front end makes of a block ([`Guest::Block`]): its code, its exit sites and the budget it needs
/// to be entered.
pub trait Block: Send + 'static {
    /// Its code.
    fn func(&self) -> &Func;

    /// Its code, to take it out or put it back.
    fn func_mut(&mut self) -> &mut Func;

    /// Its exit sites (site 0 its entry checks').
    fn exits(&self) -> &[ExitSite];

    /// The budget it needs to be entered: what its first segment may run before a check.
    fn need(&self) -> u64;
}

/// The guest ABI.
pub trait Guest: Sized + 'static {
    /// The guest's tag ([`Tag`]).
    const TAG: Tag;

    /// The register file: a block's register fields' home ([`FieldInfo::frame`] false).
    type Regs: 'static;

    /// The frame's guest part ([`Frame::guest`]).
    type Part: 'static;

    /// What a block's helpers reach: the run's I/O space and bus, a guest's trait object borrowed for the run
    /// (`exec::Ctx::ports`).
    type Ports<'a>: ?Sized
    where
        Self: 'a;

    /// What the guest's front end makes of a block ([`Block`]).
    type Block: Block;

    /// A making's copies as data, for a maker where neither a closure nor a decoded instruction can go (the
    /// browser's second worker, `exec::Executor::make_copied`).
    type Copied: Send + 'static;

    /// The fields: field `f` is entry `f.index()`.
    const FIELDS: &'static [FieldInfo];

    /// The bits field `f`'s value fits in, from 0 upwards: its width's, or fewer where the guest's register is narrower
    /// than the place it lies in.
    #[must_use]
    fn bits(f: Field) -> u8 {
        Self::FIELDS.get(f.index()).map_or(64, |i| i.w.bits())
    }

    /// The program counter: what a computed exit writes (`build::Builder::exit_with`).
    const PC: Field;

    /// The frame's budget ([`crate::frame::Head::budget`]).
    const BUDGET: Field;

    /// The frame's six counters ([`crate::frame::Head`]'s, [`crate::frame::STEPS`] … the guest's own three).
    const COUNTERS: [Field; crate::frame::NCTR];

    /// The ages ([`crate::frame::Head::ages`], at most three): fields a link's check reads as the run has made them,
    /// not from the register file.
    const AGES: &'static [Field];

    /// The memory lowering ([`Mem`]).
    const MEM: Mem;

    /// The attribute table in the guest part ([`Inst::Attr`](crate::ir::Inst::Attr): bytes), or [`Table::NONE`].
    const ATTR: Table;

    /// The fetch mirror in the guest part ([`Inst::Fetched`](crate::ir::Inst::Fetched): a 32-bit word a block, its tag
    /// above bit 8 and its lines' validity bits below), or [`Table::NONE`].
    const MIRROR: Table;

    /// The 64-bit word in the guest part where [`Guest::copr`] leaves its second result, for a lowering's code to read
    /// after the call ([`Inst::Copr`](crate::ir::Inst::Copr)'s `dst2`), or [`Table::NONE`]: no coprocessor (the
    /// executors then make no call, and the operation is refused).
    #[cfg(feature = "copr")]
    const COPR: Table = Table::NONE;

    /// Field `f` of `r` and `fr`, zero-extended from its width (the safe executor's load).
    fn get(r: &Self::Regs, fr: &Frame<Self::Part>, f: Field) -> i64;

    /// Field `f` of `r` and `fr` takes `v`'s low bits (a flag any non-zero as 1: the safe executor's store).
    fn set(r: &mut Self::Regs, fr: &mut Frame<Self::Part>, f: Field, v: i64);

    /// A link's check `c` as a comparison of one of the guest's state words: the word's number
    /// ([`Guest::state_word`]) and the bits and value `c` asks of it. It holds of the word exactly when `c` holds of
    /// its field (an age's as the run has made it). Lower words are compared first. `None`, the default: a check on
    /// its own.
    fn state_check(c: &KeyCheck) -> Option<(u8, Compare)> {
        let _ = c;
        None
    }

    /// State word `k` of `r` and `fr` under `mask`: several of the registers links check, side by side, so that one
    /// comparison makes their checks. The ages are the run's after `instr` further instructions
    /// ([`Head::age`](crate::frame::Head::age)).
    fn state_word(r: &Self::Regs, fr: &Frame<Self::Part>, k: u8, mask: u64, instr: &u64) -> u64 {
        let _ = (r, fr, k, mask, instr);
        0
    }

    /// Entry `i` of the attribute table (below [`Guest::ATTR`]'s length).
    fn attr(fr: &Frame<Self::Part>, i: usize) -> u8 {
        let _ = (fr, i);
        0
    }

    /// Word `i` of the mirror (below [`Guest::MIRROR`]'s length).
    fn mirror(fr: &Frame<Self::Part>, i: usize) -> u32 {
        let _ = (fr, i);
        0
    }

    /// Whether block `block` of the fetch mirror holds tag `tag` with every line of `lines` valid.
    fn fetched(fr: &Frame<Self::Part>, block: u8, tag: u16, lines: u8) -> bool {
        let _ = (fr, block, tag, lines);
        false
    }

    /// The soft TLB in `r` ([`Mem::Tlb`]; the native executors read it at its offset): empty for a window.
    fn tlb(r: &Self::Regs) -> &[TlbEntry] {
        let _ = r;
        &[]
    }

    /// A port read (`Inst::PortRead`): the value at `port` and what the access did. Refused by default.
    fn port_read(p: &mut Self::Ports<'_>, port: i64, at: u32) -> (i64, Access) {
        let _ = (p, port, at);
        (0, Access::Refused)
    }

    /// A port write (`Inst::PortWrite`): what the access did. Refused by default.
    fn port_write(p: &mut Self::Ports<'_>, port: i64, value: i64, at: u32) -> Access {
        let _ = (p, port, value, at);
        Access::Refused
    }

    /// A write outside the fast path's memory (`Inst::FarWrite`), over the frame (where the guest keeps what it checks
    /// first) and the run's ports: what the access did, nothing written where refused. Refused by default.
    fn far_write(fr: &mut Frame<Self::Part>, p: &mut Self::Ports<'_>, addr: i64, value: i64, at: u32) -> Access {
        let _ = (fr, p, addr, value, at);
        Access::Refused
    }

    /// A read outside the fast path's memory (`Inst::FarRead`): the value and what the access did. Refused by default.
    fn far_read(p: &mut Self::Ports<'_>, addr: i64, at: u32) -> (i64, Access) {
        let _ = (p, addr, at);
        (0, Access::Refused)
    }

    /// Two units read outside the fast path's memory in one access (`Inst::FarRead2`): the value, the first unit high,
    /// and what the access did; refused with nothing read where either unit would be. Refused by default.
    fn far_read2(p: &mut Self::Ports<'_>, addr: i64, at: u32) -> (i64, Access) {
        let _ = (p, addr, at);
        (0, Access::Refused)
    }

    /// A fetch's misses filled (`Inst::Fill`): the cycles it adds, or −1 refused (nothing done). −1 by default.
    fn fill(fr: &mut Frame<Self::Part>, p: &mut Self::Ports<'_>, lo: u32, hi: u32, frozen: bool) -> i64 {
        let _ = (fr, p, lo, hi, frozen);
        -1
    }

    /// A question to the guest's model beside the code (`Inst::Ask`): what it answers to `what` with `a` and `b`, having
    /// brought the mirror up to date. 0 by default.
    fn ask(fr: &mut Frame<Self::Part>, p: &mut Self::Ports<'_>, a: i64, b: i64, what: u32) -> i64 {
        let _ = (fr, p, a, b, what);
        0
    }

    /// A bundle's waits taken in the block (`Inst::Waits`): the cycles they add, or −1 with nothing taken where the
    /// bus wants the core back. −1 by default: a waited end leaves the block.
    fn waits(fr: &mut Frame<Self::Part>, p: &mut Self::Ports<'_>) -> i64 {
        let _ = (fr, p);
        -1
    }

    /// A coprocessor's operation (`Inst::Copr`): `op` on `a`, `b` and `c` by the guest's coprocessor, through the run's
    /// ports. Its two results, the second also left in the guest part's word [`Guest::COPR`] names, and what it did:
    /// refused (nothing done) or done. Refused by default.
    #[cfg(feature = "copr")]
    fn copr(
        fr: &mut Frame<Self::Part>,
        p: &mut Self::Ports<'_>,
        op: u32,
        a: i64,
        b: i64,
        c: i64,
    ) -> (i64, i64, Access) {
        let _ = (fr, p, op, a, b, c);
        (0, 0, Access::Refused)
    }

    /// The step crossed inside a block, past the frame's edge (`Inst::Cross`; the executors check the edge
    /// themselves first): 1 when the instruction after it may start where the run stands, else 0. 0 by default.
    fn cross_past(fr: &mut Frame<Self::Part>, p: &mut Self::Ports<'_>, now: u64, cycles: bool) -> i64 {
        let _ = (fr, p, now, cycles);
        0
    }

    /// Whether a run may cross the step at a link at all (a run limit set): an executor asks [`Guest::cross`] only
    /// then.
    fn may_cross(fr: &Frame<Self::Part>) -> bool {
        let _ = fr;
        false
    }

    /// The step crossed at a link whose successor holds but for the step's edge: whether it crossed (the caller
    /// checks the link again). False by default.
    fn cross(fr: &mut Frame<Self::Part>, p: &mut Self::Ports<'_>, l: &HeldLink, unit: u8) -> bool {
        let _ = (fr, p, l, unit);
        false
    }

    /// The field table's entry of `f` (a field outside the table: the table's first).
    #[must_use]
    #[inline(always)]
    fn info(f: Field) -> FieldInfo {
        match Self::FIELDS.get(f.index()) {
            Some(i) => *i,
            None => Self::FIELDS[0],
        }
    }

    /// The index in [`crate::frame::Head::ages`] of the age field `f`, if it is one.
    #[must_use]
    #[inline(always)]
    fn age_index(f: Field) -> Option<usize> {
        Self::AGES.iter().position(|&a| a == f)
    }
}
