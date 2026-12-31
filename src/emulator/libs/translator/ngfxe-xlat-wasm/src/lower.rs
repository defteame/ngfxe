// SPDX-License-Identifier: MPL-2.0

//! The lowering: a block's IR ([`ngfxe_xlat::ir::Func`]) as wasm, one to one (structured control, `i64` variables,
//! fields at their offsets), and blocks as one module ([`module`]); the engine's compiler allocates and schedules.
//!
//! **The ABI** (the module's imports, in this order, all from module [`IMPORT_MODULE`]):
//!
//! | Import | What |
//! |---|---|
//! | `m`, memory | the core's own linear memory (the host's: a generated module declares none — JavaScriptCore's limit on "fast memories") |
//! | `port_read(cb, port, at) -> i64` | a port's word shifted left by 2, or'ed with the access's code ([`ngfxe_xlat::exec::Access::code`]) |
//! | `port_write(cb, port, value, at) -> i64` | the access's code |
//! | `far_read(cb, word, at) -> i64` | another page's data word, as `port_read` |
//! | `log_write(cb, word)` | a data word a block wrote (a module lowered with [`Lowering::log_writes`]: the lockstep's comparison) |
//! | `fill(cb, frame, lo, hi \| frozen << 31) -> i64` ([`ngfxe_xlat::exec::abi::fill_end`]) | a bundle's own fetch through the instruction cache, its misses filled (`Inst::Fill`, the guest's `Guest::fill` over the frame and the run's ports): the cycles it adds, or −1 |
//! | `cross(cb, frame, now, cycles) -> i64` | the machine's step crossed inside a block (`Inst::Cross`, `ngfxe_xlat::exec::cross_in` over the frame and the run's ports), past the frame's edge: 1 or 0 |
//! | `copr(cb, frame, op, a, b, c) -> i64` | with the feature `copr`, and only in a module whose blocks hold one (or a long far read): a coprocessor's operation (`Inst::Copr`, the guest's `Guest::copr`), its first result shifted left by 2, or'ed with its code; the second left in the frame at the guest's table |
//! | `far_read2(cb, word, at) -> i64` | only in a module whose blocks hold one (or a bundle's waits): two units of another page in one access (`Inst::FarRead2`), their value (the first unit high) shifted left by 2, or'ed with the access's code |
//! | `waits(cb, frame) -> i64` | only in a module whose blocks hold one (or a far write): a bundle's waits taken in the block (`Inst::Waits`, the guest's `Guest::waits` over the frame and the run's ports): the cycles they add, or −1 |
//! | `far_write(cb, frame, word, value, at) -> i64` | only in a module whose blocks hold one (or a question): a write outside the fast path (`Inst::FarWrite`, the guest's `Guest::far_write` over the frame and the run's ports): the access's code |
//!
//! | `ask(cb, frame, a, b, what) -> i64` | only in a module whose blocks hold one: a question to the guest's model (`Inst::Ask`, the guest's `Guest::ask` over the frame and the run's ports): the answer |
//! | `jump(regs, mem, frame, cb, entry, func) -> i64` | only in a module whose links into other functions are followed in its code (with every import before it, [`JUMPING`]): the block `entry` of the table's function `func`, by a tail call ([`jumper`]) |
//!
//! The optional imports ([`optional_imports`]: `copr` with the feature, then `far_read2`, `waits`, `far_write`, `ask`;
//! then `jump`) keep their indices in every module: a module that calls one imports every one before it too, so a
//! block's code is the same in any module.
//!
//! A module exports its functions as `b0`, `b1`, … ([`export_name`]); the host puts them into the core's function
//! table. No generated module imports the table: V8 kept a copy of it for each module that does, for good (measured
//! with 12,000 entries: 630 KB a module in V8 12.4 and 12.9, none in 13.6 and 15.9). One small module imports it for all
//! ([`jumper`]) where links into other functions are followed. A function holds one block or a **group** of them
//! ([`lower_group`]: JavaScriptCore counts calls per function toward its optimising tier, so a group's blocks share one
//! count): `(regs, mem, frame, cb, entry: i32) -> i64`, that is the core's register file, the internal RAM's first
//! byte, the [`ngfxe_xlat::frame::Frame`], the host's context for the trampolines, and the block to run (by a
//! `br_table`). It returns the block's exit site; at a chain point, the point above its 16 bits ([`chain_exit`]: the
//! executor's run follows its link); in a function that follows links itself, the slot of the block that left plus
//! one above bit 32 (a link within the function is a tail call of itself, read from its [`Cell`]; one into another
//! function a tail call of `jump`, which makes one through the table, so a chain of any length takes the stack of one
//! call). Each block's code is
//! lowered once ([`frag`]) over locals every function declares alike (the exit's, a scratch, then the IR's variables,
//! as few as their ranges allow, `locals_of`) and goes into its function whole. Generic over the guest ([`Guest`]).
//! **What it can touch** (the safety argument of the host's call, `crate::js`): the fields of the register file and
//! the frame at their offsets (the guest's table, [`Guest::FIELDS`], each inside its base), the run's memory through
//! the guest's [`Mem`] (a window's unit at `mem + ((a & mask) << shift)`, the address masked to the units the slice
//! holds as the safe executor masks it — the C55x's `mem + 2·(w & 0xFFFF)`; a TLB's entry in the register file and its
//! unit at `mem + ((va + addend) & (bytes − 1) & !(width − 1))`), the attribute table at
//! `frame + attr + (p & (len − 1))` (the C55x's granules, `& 0x7FF`), the fetch mirror at static offsets inside the
//! frame (`Inst::Fetched`), with the feature `copr` the coprocessor's second result at its static offset there; and, to
//! read only, its links' cells at the addresses the executor gave it and four bytes at
//! a register's offset in the register file (a link's check, the offset at least four bytes from the file's end);
//! nothing else.
//!
//! The private parts, their public functions re-exported here:
//!
//! | Part | What |
//! |---|---|
//! | `abi` | the module made: the export names, the imports, the module's sections |
//! | `emit` | the emitter: the IR's instructions as a function's code |
//! | `analysis` | the analyses a lowering runs first: definitions and uses, widths, homes, the lean prologue, inlining, locals |
//! | `group` | a group of blocks as one function ([`lower_group`]) and the link routines its code follows |

mod abi;
mod analysis;
mod emit;
mod group;

#[cfg(feature = "copr")]
pub use abi::module_copr;
pub use abi::{export_name, jumper, module, module_named, module_with};
pub use group::lower_group;

use analysis::{fits_of, homes_of, inlined, lean, locals_of};
use emit::ma;

use alloc::vec::Vec;

use alloc::string::String;
use core::marker::PhantomData;

use ngfxe_xlat::exec::abi::{CODE_BITS, CODE_MASK, chain_exit, fill_end};
use ngfxe_xlat::field::{Field, W};
use ngfxe_xlat::frame::{Head, part_offset};
use ngfxe_xlat::guest::Guest;
use ngfxe_xlat::ir::{Acc, Bin, Func, Inst, Order, Un, Val};
use ngfxe_xlat::mem::{Mem, TLB_ADDEND, TLB_ENTRY, TLB_READ, TLB_WRITE};
use wasm_encoder::{
    BlockType, CodeSection, Encode, EntityType, ExportKind, ExportSection, Function, FunctionSection, ImportSection,
    Instruction as I, MemArg, MemoryType, Module, NameMap, NameSection, RefType, TableType, TypeSection, ValType,
};

/// The module every import comes from.
pub const IMPORT_MODULE: &str = "x";
/// The imported functions, in their index order ([`module`]'s import section).
pub const IMPORTED_FUNCS: [&str; 6] = ["port_read", "port_write", "far_read", "log_write", "fill", "cross"];

/// The import a module whose blocks hold a coprocessor's operation takes after [`IMPORTED_FUNCS`] (its own functions
/// then one place on); every other module's imports are as without it.
#[cfg(feature = "copr")]
pub const COPR_FUNC: &str = "copr";

/// The import a module whose blocks hold a long far read takes after [`IMPORTED_FUNCS`] (with the feature `copr`,
/// after the coprocessor's, `COPR_FUNC`, which the module then imports too); every other module's imports are as
/// without it.
pub const FAR_READ2_FUNC: &str = "far_read2";

/// The import a module whose blocks hold a bundle's waits takes after [`FAR_READ2_FUNC`] (which, and the
/// coprocessor's with the feature `copr`, the module then imports too); every other module's imports are as without
/// it.
pub const WAITS_FUNC: &str = "waits";

/// The import a module whose blocks hold a far write takes after [`WAITS_FUNC`] (which, and every optional import
/// before it, the module then imports too); every other module's imports are as without it.
pub const FAR_WRITE_FUNC: &str = "far_write";

/// The import a module whose blocks ask the guest's model takes after [`FAR_WRITE_FUNC`] (which, and every optional
/// import before it, the module then imports too); every other module's imports are as without it.
pub const ASK_FUNC: &str = "ask";

/// The import a module whose links into other functions are followed in its code takes after [`ASK_FUNC`] (and every
/// optional import before it): the way there ([`jumper`]).
pub const JUMP_FUNC: &str = "jump";
/// What [`jumper`]'s module imports from [`IMPORT_MODULE`]: the core's function table.
pub const TABLE: &str = "t";

/// The imported functions' indices; the module's own follow.
const PORT_READ: u32 = 0;
const PORT_WRITE: u32 = 1;
const FAR_READ: u32 = 2;
const LOG_WRITE: u32 = 3;
const FILL: u32 = 4;
const CROSS: u32 = 5;
const IMPORTED: u32 = 6;
/// The coprocessor's call, in a module that imports it ([`COPR_FUNC`]).
#[cfg(feature = "copr")]
const COPR: u32 = IMPORTED;
/// The long far read's call, in a module that imports it ([`FAR_READ2_FUNC`]): after the coprocessor's.
const FAR_READ2: u32 = if cfg!(feature = "copr") { IMPORTED + 1 } else { IMPORTED };
/// A bundle's waits' call, in a module that imports it ([`WAITS_FUNC`]): after the long far read's.
const WAITS: u32 = FAR_READ2 + 1;
/// A far write's call, in a module that imports it ([`FAR_WRITE_FUNC`]): after a bundle's waits'.
const FAR_WRITE: u32 = WAITS + 1;
/// A question's call, in a module that imports it ([`ASK_FUNC`]): after a far write's, whose type it has.
const ASK: u32 = FAR_WRITE + 1;
/// The jump into another function, in a module that imports it ([`JUMP_FUNC`]): after a question's.
const JUMP: u32 = ASK + 1;
/// The optional imports of a module whose links into other functions are followed in its code: every one, the jump the
/// last ([`module_with`]).
pub const JUMPING: u32 = JUMP + 1 - IMPORTED;

/// The type section's entries.
const T_BLOCK: u32 = 0;
const T_READ: u32 = 1;
const T_WRITE: u32 = 2;
const T_LOG: u32 = 3;
const T_FILL: u32 = 4;
/// `copr(cb, frame, op, a, b, c)`'s type, in a module that imports it.
#[cfg(feature = "copr")]
const T_COPR: u32 = 5;
/// `waits(cb, frame)`'s type, in a module that imports it (after the coprocessor's, with the feature `copr`).
const T_WAITS: u32 = if cfg!(feature = "copr") { 6 } else { 5 };
/// `far_write(cb, frame, word, value, at)`'s type, in a module that imports it (after the waits').
const T_FAR_WRITE: u32 = T_WAITS + 1;
/// `jump(regs, mem, frame, cb, entry, func)`'s type, in a module that imports it (after a far write's).
const T_JUMP: u32 = T_FAR_WRITE + 1;

/// How blocks are lowered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lowering {
    /// Every data word a block writes also goes to `log_write` (the lockstep's memory comparison; the production
    /// executor's blocks call nothing on a store).
    pub log_writes: bool,
    /// Blocks chained: a chain point's exit carries its point ([`chain_exit`]), and a block's counters go on from the
    /// frame's.
    pub chain: bool,
}

impl Default for Lowering {
    fn default() -> Lowering {
        Lowering {
            log_writes: false,
            chain: true,
        }
    }
}

/// The labels open around the instruction being emitted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Label {
    /// A group function's link routine (a chain point whose cell holds a link branches to it).
    Link,
    /// The group's end (every block's code branches there after its epilogue).
    Done,
    /// A group's case not yet reached (the `br_table`'s targets).
    Case,
    /// A block's segment not yet reached: the code from a resume point on ([`L::resumable`]'s `br_table` targets).
    Resume,
    Exit,
    If,
    Brk(u32),
    Cont(u32),
}

/// The lowering's state: the code it writes (a block's [`Frag`], or a function's own code around fragments).
struct L<'a, G: Guest> {
    f: &'a mut Vec<u8>,
    labels: Vec<Label>,
    loops: u32,
    opts: Lowering,
    /// The block being lowered's chain points (with [`Lowering::chain`]).
    chains: Vec<u16>,
    /// Each IR variable's local, from `VAR0` (`locals_of`).
    map: Vec<u32>,
    /// The variables computed where they are read (`inlined`), and each one's definition while it waits for its read.
    inl: Vec<bool>,
    pending: Vec<Option<Inst>>,
    /// Each IR variable's home, when it lives in its field (`homes_of`).
    homes: Vec<Option<Field>>,
    /// The bits each IR variable's values fit in (`fits_of`; 64 where not known).
    fit: Vec<u8>,
    guest: PhantomData<G>,
}

/// The `entry` of a warming call: no block's (an executor passes a group's case, below its count of blocks). A function
/// called with it returns 0 at once, before it reads a field, the memory or a link and before any call, so another
/// worker may call each function of a module once, its own instance over stand-in imports, and the engine compiles the
/// function there (it compiles a function whole at its first call): the core's worker, given that compiled module,
/// then runs code compiled already (`crate::js`'s warming).
pub const WARM_ENTRY: u32 = u32::MAX;

/// The parameters.
const REGS: u32 = 0;
const MEM: u32 = 1;
const FRAME: u32 = 2;
const CB: u32 = 3;
const ENTRY: u32 = 4;
/// The locals every function declares alike, so that a block's code reads the same in any function it goes into
/// ([`Frag`]): the exit site's `i64`, an `i32` scratch, then the IR's variables.
const EXIT: u32 = 5;
const SCRATCH: u32 = 6;
const VAR0: u32 = 7;

/// A block lowered once, over the locals every function declares alike, so the same bytes fit any function as a
/// group's case ([`lower_group`]). It leaves its exit's value in the exit local.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frag {
    /// The code.
    pub code: Vec<u8>,
    /// The variables it uses.
    pub nvars: u32,
    /// The frame's counter the budget counts (`Func::unit`): what a chain point's link checks.
    pub unit: u8,
    /// It calls the coprocessor (an `Inst::Copr`): its module imports [`COPR_FUNC`].
    #[cfg(feature = "copr")]
    pub copr: bool,
    /// It reads two far units in one access (an `Inst::FarRead2`): its module imports [`FAR_READ2_FUNC`].
    pub far2: bool,
    /// It takes a bundle's waits (an `Inst::Waits`): its module imports [`WAITS_FUNC`].
    pub waits: bool,
    /// It writes outside the fast path (an `Inst::FarWrite`): its module imports [`FAR_WRITE_FUNC`].
    pub far_write: bool,
    /// It asks the guest's model (an `Inst::Ask`): its module imports [`ASK_FUNC`].
    pub asks: bool,
}

impl Frag {
    /// Its bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.code.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.code.is_empty()
    }
}

/// Block `f` lowered once ([`Frag`]): its variables in as few locals as their ranges allow (`locals_of`).
#[must_use]
pub fn frag<G: Guest>(f: &Func, opts: Lowering) -> Frag {
    let pro: Vec<Inst> = if opts.chain {
        // the counters from the frame's (a chain's go on from block to block): a counter's variable, set to 0 in the
        // prologue and stored by the epilogue, loaded instead
        let counter = |v: u32| {
            f.epilogue.iter().find_map(|i| match i {
                Inst::Store(fld, Val::V(x)) if *x == v && G::COUNTERS.contains(fld) => Some(*fld),
                _ => None,
            })
        };
        f.prologue
            .iter()
            .map(|i| match i {
                Inst::Set(v, Val::C(0)) => counter(*v).map_or_else(|| i.clone(), |fld| Inst::Load(*v, fld)),
                _ => i.clone(),
            })
            .collect()
    } else {
        f.prologue.clone()
    };
    // the cached fields in their homes: their prologue's definitions and epilogue's stores gone
    let homes = homes_of(&pro, &f.body, &f.epilogue, f.nvars);
    let homed: Vec<bool> = homes.iter().map(Option::is_some).collect();
    let is_home = |v: &u32| homed.get(*v as usize).copied().unwrap_or(false);
    let pro: Vec<Inst> = pro
        .into_iter()
        .filter(|x| !matches!(x, Inst::Load(v, _) | Inst::Set(v, Val::C(_)) if is_home(v)))
        .collect();
    let epi0: Vec<Inst> = f
        .epilogue
        .iter()
        .filter(
            |x| !matches!(x, Inst::Store(fld, Val::V(v)) if homes.get(*v as usize).copied().flatten() == Some(*fld)),
        )
        .cloned()
        .collect();
    // the block's code made for the engines' baseline tiers: the stores that change nothing dropped (an epilogue's
    // store of a value as the prologue loaded it, and a load nothing reads), the values used once computed where they
    // are used (on wasm's operand stack, with no local), the variables whose ranges do not meet sharing a local
    let (pro, epi) = lean(pro, &f.body, &epi0, f.nvars);
    let (inl, reads) = inlined(&pro, &f.body, &epi, f.nvars, &homed);
    // a home has no local: skipped as an inlined value is (it has no reads of its own)
    let skip: Vec<bool> = inl.iter().zip(&homed).map(|(a, b)| *a || *b).collect();
    let (map, nvars) = locals_of(&pro, &f.body, &epi, f.nvars, &skip, &reads);
    let fit = fits_of::<G>(&pro, &f.body, &epi, f.nvars, &homes);
    let mut code = Vec::new();
    let mut l = L::<G> {
        f: &mut code,
        labels: Vec::new(),
        loops: 0,
        opts,
        chains: if opts.chain { f.chains.clone() } else { Vec::new() },
        map,
        pending: alloc::vec![None; inl.len()],
        inl,
        homes,
        fit,
        guest: PhantomData,
    };
    l.insts(&pro);
    l.i(I::Block(BlockType::Empty));
    l.labels.push(Label::Exit);
    if f.resumes.is_empty() {
        l.insts(&f.body);
    } else {
        l.resumable(&f.body, &f.resumes);
    }
    l.labels.pop();
    l.i(I::End);
    l.insts(&epi);
    Frag {
        code,
        nvars,
        unit: f.unit,
        #[cfg(feature = "copr")]
        copr: calls_copr::<G>(f),
        far2: calls_far2(f),
        waits: calls_waits(f),
        far_write: calls_far_write(f),
        asks: calls_ask(f),
    }
}

/// Whether block `f`'s code calls guest `G`'s coprocessor: it holds a coprocessor's operation (`Inst::Copr`) and the
/// guest has one (else the operation is lowered as refused, with no call).
#[cfg(feature = "copr")]
#[must_use]
pub fn calls_copr<G: Guest>(f: &Func) -> bool {
    G::COPR.len != 0 && holds(f, |y| matches!(y, Inst::Copr { .. }))
}

/// Whether block `f`'s code calls the long far read: it holds one (`Inst::FarRead2`).
#[must_use]
pub fn calls_far2(f: &Func) -> bool {
    holds(f, |y| matches!(y, Inst::FarRead2 { .. }))
}

/// Whether block `f`'s code calls a bundle's waits: it holds one (`Inst::Waits`).
#[must_use]
pub fn calls_waits(f: &Func) -> bool {
    holds(f, |y| matches!(y, Inst::Waits { .. }))
}

/// Whether block `f`'s code calls a far write: it holds one (`Inst::FarWrite`).
#[must_use]
pub fn calls_far_write(f: &Func) -> bool {
    holds(f, |y| matches!(y, Inst::FarWrite { .. }))
}

/// Whether block `f`'s code calls the guest's model: it holds a question (`Inst::Ask`).
#[must_use]
pub fn calls_ask(f: &Func) -> bool {
    holds(f, |y| matches!(y, Inst::Ask { .. }))
}

/// Whether block `f` holds an instruction `is` picks.
fn holds(f: &Func, is: fn(&Inst) -> bool) -> bool {
    let mut found = false;
    for x in f.prologue.iter().chain(&f.body).chain(&f.epilogue) {
        x.walk(&mut |y| found |= is(y));
    }
    found
}

/// The optional imports a module of `frags` takes after [`IMPORTED_FUNCS`]: every one up to the last its blocks call
/// ([`ASK_FUNC`], [`FAR_WRITE_FUNC`], [`WAITS_FUNC`], [`FAR_READ2_FUNC`], with the coprocessor's before them under the
/// feature `copr`), so each keeps its index in every module. Its own functions are that many places on.
#[must_use]
pub fn optional_imports(frags: &[&Frag]) -> u32 {
    if frags.iter().any(|f| f.asks) {
        return ASK + 1 - IMPORTED;
    }
    if frags.iter().any(|f| f.far_write) {
        return FAR_WRITE + 1 - IMPORTED;
    }
    if frags.iter().any(|f| f.waits) {
        return WAITS + 1 - IMPORTED;
    }
    if frags.iter().any(|f| f.far2) {
        return FAR_READ2 + 1 - IMPORTED;
    }
    #[cfg(feature = "copr")]
    if frags.iter().any(|f| f.copr) {
        return COPR + 1 - IMPORTED;
    }
    0
}

/// A function's locals for blocks of `nvars` variables at most, laid out alike in every function.
fn locals(nvars: u32) -> Function {
    Function::new([(1, ValType::I64), (1, ValType::I32), (nvars, ValType::I64)])
}

/// A function of the blocks `fs`, the `entry` parameter choosing among them; it returns the chosen block's exit and
/// follows no link (a [`lower_group`] with no cells).
#[must_use]
pub fn lower<G: Guest>(fs: &[&Func], opts: Lowering) -> Function {
    let frags: Vec<Frag> = fs.iter().map(|f| frag::<G>(f, opts)).collect();
    let blocks: Vec<GroupBlock<'_>> = frags
        .iter()
        .map(|f| GroupBlock {
            frag: f,
            slot: 0,
            cells: &[],
        })
        .collect();
    lower_group::<G>(&blocks, 0, opts, false)
}

/// A link cell: the executor's copy of a chain point's link ([`ngfxe_xlat::exec::HeldLink`]) in the core's memory,
/// which a group function's code reads. Its generation is 0 where the code cannot follow the link; the block then
/// returns and the executor's run follows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, align(8))]
pub struct Cell {
    /// The links' generation the link was set at (0: not followed in the code).
    pub generation: u64,
    /// `HeldLink::need`.
    pub need: u64,
    /// `HeldLink::link`: the frame's `link` once it is followed.
    pub link: u64,
    /// `HeldLink::delta`.
    pub delta: [i64; ngfxe_xlat::frame::NCTR],
    /// The successor's case in the function.
    pub case: u32,
    /// `HeldLink::entry`.
    pub entry: u32,
    /// The budget's counter's offset in the frame (the block's `Func::unit`).
    pub counter: u32,
    /// `HeldLink::checks`, each `(offset, mask, value, ne)`: the register file's four bytes at `offset`, masked,
    /// equal to `value` (or not, when `ne` is 1). The mask lies within the register's width and the offset at least
    /// four bytes from the file's end; `(0, 0, 0, 0)` always holds.
    pub checks: [[u32; 4]; CELL_CHECKS],
    /// The successor's function in the core's table; 0: the function the block is in. The last field, so the others lie
    /// where they do for code that never reads it.
    pub func: u32,
}

/// The most state checks a [`Cell`] holds (a link may make up to `ngfxe_xlat::exec::LINK_CHECKS`; the executor's run
/// follows one that makes more, and the group function's link routine makes these few unconditionally).
pub const CELL_CHECKS: usize = 4;

/// A block of a group function: its code, its slot and its chain points' cells.
#[derive(Clone, Copy, Debug)]
pub struct GroupBlock<'a> {
    /// Its code.
    pub frag: &'a Frag,
    /// Its slot in the executor.
    pub slot: u32,
    /// Its chain points' exit values ([`chain_exit`]) and [`Cell`] addresses.
    pub cells: &'a [(i64, u32)],
}

/// The frame's fields a link's code reads and writes (the engine's head, at the frame's start).
const LINK_GEN: u32 = core::mem::offset_of!(Head, link_gen) as u32;
const BUDGET: u32 = core::mem::offset_of!(Head, budget) as u32;
const F_ENTRY: u32 = core::mem::offset_of!(Head, entry) as u32;
const F_EDGE: u32 = core::mem::offset_of!(Head, edge) as u32;
const F_LINK: u32 = core::mem::offset_of!(Head, link) as u32;
const F_HOPS: u32 = core::mem::offset_of!(Head, hops) as u32;
/// A cell's fields.
const C_NEED: u32 = core::mem::offset_of!(Cell, need) as u32;
const C_LINK: u32 = core::mem::offset_of!(Cell, link) as u32;
const C_DELTA: u32 = core::mem::offset_of!(Cell, delta) as u32;
const C_CASE: u32 = core::mem::offset_of!(Cell, case) as u32;
const C_ENTRY: u32 = core::mem::offset_of!(Cell, entry) as u32;
const C_COUNTER: u32 = core::mem::offset_of!(Cell, counter) as u32;
const C_FUNC: u32 = core::mem::offset_of!(Cell, func) as u32;
const C_CHECKS: u32 = core::mem::offset_of!(Cell, checks) as u32;

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_xlat::field::{Field, W};
    use ngfxe_xlat::ir::{Acc, Bin, Func, Inst, Order, Un, Val};
    use ngfxe_xlat_testkit::toy::{BUDGET, R, Toy};

    use super::{Lowering, homes_of, inlined, lean, locals_of, module};

    fn frag(f: &Func, l: Lowering) -> super::Frag {
        super::frag::<Toy>(f, l)
    }

    fn lower(fs: &[&Func], l: Lowering) -> wasm_encoder::Function {
        super::lower::<Toy>(fs, l)
    }

    fn fits_of(pro: &[Inst], body: &[Inst], epi: &[Inst], n: u32, homes: &[Option<Field>]) -> Vec<u8> {
        super::fits_of::<Toy>(pro, body, epi, n, homes)
    }

    /// The toy's 32-bit little-endian access, leaving at exit site 1 when its TLB misses.
    const LE32: Acc = Acc::new(W::B32, Order::Le, 1);

    /// A module of a few blocks has the shape the hosts expect: the magic, the version, and grows with its blocks.
    #[test]
    fn a_module_of_blocks_is_well_formed() {
        let f = Func {
            nvars: 3,
            prologue: vec![Inst::Load(0, R[0])],
            body: vec![Inst::Loop(vec![
                Inst::Bin(1, Bin::Eq, Val::V(0), Val::C(0)),
                Inst::If(Val::V(1), vec![Inst::Exit(3)], vec![]),
                Inst::Read(2, Val::V(0), LE32),
                Inst::Un(2, Un::Rev16, Val::V(2)),
                Inst::Write(Val::C(0x100), Val::V(2), LE32),
                Inst::Bin(0, Bin::Sub, Val::V(0), Val::C(1)),
            ])],
            epilogue: vec![Inst::Store(R[0], Val::V(0))],
            ..Func::default()
        };
        let one = module(&[lower(&[&f], Lowering::default())]);
        assert_eq!(&one[..8], b"\0asm\x01\0\0\0");
        let two = module(&[
            lower(&[&f], Lowering::default()),
            lower(
                &[&f],
                Lowering {
                    log_writes: true,
                    ..Lowering::default()
                },
            ),
        ]);
        assert!(two.len() > one.len());
        let group = module(&[lower(&[&f, &f, &f], Lowering::default())]);
        assert!(group.len() > one.len());
    }

    /// Every function opens with the warming entry's test, before anything else of its code: `local.get entry;
    /// i32.const -1; i32.eq; if; i64.const 0; return; end`, right after its locals (three runs: the exit's, the
    /// scratch, the variables).
    #[test]
    fn every_function_returns_at_once_for_the_warming_entry() {
        const GUARD: [u8; 11] = [0x20, 4, 0x41, 0x7f, 0x46, 0x04, 0x40, 0x42, 0, 0x0f, 0x0b];
        assert_eq!(super::WARM_ENTRY.cast_signed(), -1);
        let f = Func {
            nvars: 3,
            prologue: vec![Inst::Load(0, R[0])],
            body: vec![Inst::Read(1, Val::V(0), LE32), Inst::Exit(2)],
            epilogue: vec![Inst::Store(R[0], Val::V(1))],
            ..Func::default()
        };
        let m = module(&[lower(&[&f], Lowering::default()), lower(&[&f, &f], Lowering::default())]);
        // each function's locals end `1 i32, n i64`, then the test
        let at: Vec<usize> = (5..m.len() - GUARD.len())
            .filter(|&i| m[i..i + GUARD.len()] == GUARD && m[i - 1] == 0x7e && m[i - 4..i - 2] == [1, 0x7f])
            .collect();
        assert_eq!(at.len(), 2, "one test a function, right after its locals");
    }

    /// A module's bytes are the same with the feature `copr` and without it (the FNV-1a of a module of the toy's
    /// blocks, fixed here, holds in both builds); with it, only a module that calls the coprocessor imports its call,
    /// after the six.
    #[test]
    fn modules_without_the_coprocessor_are_the_same_in_both_builds() {
        let f = Func {
            nvars: 3,
            prologue: vec![Inst::Load(0, R[0])],
            body: vec![Inst::Loop(vec![
                Inst::Bin(1, Bin::Eq, Val::V(0), Val::C(0)),
                Inst::If(Val::V(1), vec![Inst::Exit(3)], vec![]),
                Inst::Read(2, Val::V(0), LE32),
                Inst::Bin(0, Bin::Sub, Val::V(0), Val::C(1)),
            ])],
            epilogue: vec![Inst::Store(R[0], Val::V(0))],
            ..Func::default()
        };
        let bodies = [lower(&[&f, &f], Lowering::default())];
        let plain = module(&bodies);
        let fnv = plain.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
        });
        assert_eq!(fnv, 0x67AB_4AC1_3B60_F90C, "{} bytes", plain.len());
        #[cfg(feature = "copr")]
        {
            let has = |m: &[u8], s: &[u8]| m.windows(s.len()).any(|w| w == s);
            let copr = super::module_copr(&bodies, None);
            assert!(!has(&plain, b"\x04copr") && has(&copr, b"\x04copr"));
            assert_eq!(&copr[..8], b"\0asm\x01\0\0\0");
            assert!(copr.len() > plain.len());
        }
    }

    /// A block that reads a far long word calls its import, which only its module takes: after the six (with the
    /// feature `copr`, after the coprocessor's call, which the module then takes too, so each call's index is the same
    /// in every module); a module without one is as it was (the FNV above).
    #[test]
    fn only_a_module_whose_blocks_read_far_longs_imports_their_call() {
        let f = Func {
            nvars: 3,
            prologue: vec![Inst::Load(0, R[0])],
            body: vec![
                Inst::FarRead2 {
                    dst: 1,
                    ok: 2,
                    word: Val::V(0),
                    at: 4,
                },
                Inst::If(Val::V(2), vec![Inst::Exit(1)], vec![]),
            ],
            epilogue: vec![Inst::Store(R[0], Val::V(1))],
            ..Func::default()
        };
        let plain = Func {
            body: vec![Inst::Set(1, Val::C(5))],
            ..f.clone()
        };
        let (far, near) = (frag(&f, Lowering::default()), frag(&plain, Lowering::default()));
        assert!(far.far2 && !near.far2);
        assert_eq!(super::optional_imports(&[&near]), 0);
        let n = super::optional_imports(&[&near, &far]);
        assert_eq!(n, if cfg!(feature = "copr") { 2 } else { 1 });
        let bodies = [lower(&[&f], Lowering::default())];
        let with = super::module_with(&bodies, None, n);
        let find = |m: &[u8], s: &[u8]| m.windows(s.len()).position(|w| w == s);
        let at = find(&with, b"\x09far_read2").expect("the long far read's import");
        assert_eq!(find(&module(&bodies), b"\x09far_read2"), None);
        #[cfg(feature = "copr")]
        assert!(find(&with, b"\x04copr").is_some_and(|c| c < at));
        // the call's index: the import after the six (and the coprocessor's)
        let call = [0x10, u8::try_from(super::FAR_READ2).expect("one byte")];
        assert!(find(&with[at..], &call).is_some());
    }

    /// A module of blocks whose links stay in their function, or are the run's, is the same with the jump in this crate as
    /// before it came: the FNV-1a of one fixed here, the cells' addresses given.
    #[test]
    fn a_group_that_does_not_jump_is_as_it_was() {
        let f = |k: i64| Func {
            nvars: 2,
            prologue: vec![Inst::Load(0, R[0])],
            body: vec![
                Inst::Bin(1, Bin::Add, Val::V(0), Val::C(k)),
                Inst::If(Val::V(1), vec![Inst::Exit(1)], vec![]),
                Inst::Exit(2),
            ],
            epilogue: vec![Inst::Store(R[0], Val::V(1))],
            chains: vec![1, 2],
            ..Func::default()
        };
        let codes = [1, 2, 3].map(|k| frag(&f(k), Lowering::default()));
        let cells = [0u32, 1, 2].map(|k| [(1 << 16 | 1, 4096 + 320 * k), (2 << 16 | 2, 4256 + 320 * k)]);
        let blocks: Vec<_> = (0..3)
            .map(|k| super::GroupBlock {
                frag: &codes[k],
                slot: 40 + k as u32,
                cells: if k == 1 { &[] } else { &cells[k] },
            })
            .collect();
        let m = module(&[
            super::lower_group::<Toy>(&blocks, 0, Lowering::default(), false),
            super::lower_group::<Toy>(&blocks[..1], 1, Lowering::default(), false),
        ]);
        let fnv = m.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
        });
        assert_eq!(fnv, 0xB284_DE49_24BE_9D22, "{} bytes", m.len());
    }

    /// A function that follows links into others imports the jump after every other call, and names its block in the exit
    /// though it has no links of its own; the jump's own module is one tail call through the table it imports.
    #[test]
    fn a_function_whose_links_leave_it_imports_the_jump() {
        let f = Func {
            nvars: 1,
            prologue: vec![Inst::Load(0, R[0])],
            body: vec![Inst::Bin(0, Bin::Add, Val::V(0), Val::C(1)), Inst::Exit(2)],
            epilogue: vec![Inst::Store(R[0], Val::V(0))],
            chains: vec![2],
            ..Func::default()
        };
        let code = frag(&f, Lowering::default());
        let of = |cells: &[(i64, u32)], jumps: bool| {
            let block = super::GroupBlock {
                frag: &code,
                slot: 6,
                cells,
            };
            let n = if jumps { super::JUMPING } else { 0 };
            super::module_with(
                &[super::lower_group::<Toy>(&[block], n, Lowering::default(), jumps)],
                None,
                n,
            )
        };
        let find = |m: &[u8], s: &[u8]| m.windows(s.len()).position(|w| w == s);
        let (with, without) = (of(&[(1 << 16 | 2, 4096)], true), of(&[(1 << 16 | 2, 4096)], false));
        let at = find(&with, b"\x04jump").expect("the jump's import");
        assert_eq!(find(&without, b"\x04jump"), None);
        assert!(find(&with, b"\x03ask").is_some_and(|a| a < at));
        // return_call of the import, and of the function itself after it
        let jump = u8::try_from(super::JUMP).expect("one byte");
        assert!(find(&with[at..], &[0x12, jump, 0x0b]).is_some());
        assert!(find(&with[at..], &[0x12, jump + 1]).is_some());
        // the slot plus one above bit 32
        let named = [0x42, 0x80, 0x80, 0x80, 0x80, 0xf0, 0x00, 0x84];
        assert!(find(&of(&[], true), &named).is_some() && find(&of(&[], false), &named).is_none());
        let j = super::jumper();
        assert_eq!(&j[..8], b"\0asm\x01\0\0\0");
        assert!(find(&j, &[0x20, 5, 0x13, 0, 0, 0x0b]).is_some());
    }

    /// The locals: values whose ranges do not meet share one; a value read before it is written keeps its own (its
    /// wasm 0); a value that appears in a loop holds its local the whole loop.
    #[test]
    fn values_share_locals_only_where_their_ranges_do_not_meet() {
        // v0 = r0; v1 = v0 + 1; v2 = v1 * 2 (v1 dead after); v3 read before any write; loop { v4 = v2 + v4 }
        let pro = vec![Inst::Load(0, R[0])];
        let body = vec![
            Inst::Bin(1, Bin::Add, Val::V(0), Val::C(1)),
            Inst::Bin(2, Bin::Mul, Val::V(1), Val::C(2)),
            Inst::Bin(5, Bin::Add, Val::V(3), Val::C(1)),
            Inst::Loop(vec![
                Inst::Bin(4, Bin::Add, Val::V(2), Val::V(4)),
                Inst::If(Val::V(4), vec![Inst::Exit(1)], vec![]),
            ]),
        ];
        let epi = vec![Inst::Store(R[0], Val::V(5))];
        let none = vec![false; 6];
        let (map, n) = locals_of(&pro, &body, &epi, 6, &none, &[]);
        // pinned, a local each shared with nothing: v3 and v4 read before any write, v5 read by the epilogue without
        // the prologue setting it
        for p in [3, 4, 5] {
            assert!((0..6).filter(|&v| v != p).all(|v| map[v] != map[p]), "v{p}");
        }
        // v1 starts where v0 ends: not the same instruction, so v1 cannot take v0's local there; v2 takes v0's
        assert_ne!(map[1], map[0]);
        assert_eq!(map[2], map[0]);
        // v3 is read before any write: a local of its own, shared with nothing
        assert!((0..6).filter(|&v| v != 3).all(|v| map[v] != map[3]));
        // v4 goes round the loop with v2 read in it: never v2's
        assert_ne!(map[4], map[2]);
        assert!(n < 6);
    }

    /// A value read once is computed where it is read unless what its expression reads is set between.
    #[test]
    fn a_value_used_once_moves_to_its_use_unless_its_operands_change() {
        let body = vec![
            Inst::Bin(1, Bin::Add, Val::V(0), Val::C(1)),
            Inst::Bin(2, Bin::Add, Val::V(0), Val::C(2)),
            Inst::Set(0, Val::C(7)),
            Inst::Store(R[1], Val::V(1)),
            Inst::Bin(3, Bin::GtS, Val::V(0), Val::C(3)),
            Inst::If(Val::V(3), vec![Inst::Exit(1)], vec![]),
            Inst::Store(R[2], Val::V(2)),
        ];
        let pro = vec![Inst::Load(0, R[0])];
        let (inl, _) = inlined(&pro, &body, &[], 4, &[]);
        // v1 reads v0, set again before v1's read: kept in a local; v3 moves into the If's condition; v2 likewise kept
        assert!(!inl[1]);
        assert!(!inl[2]);
        assert!(inl[3]);
    }

    /// A variable the prologue loads from a field (or sets to the entry's value) and the epilogue stores back to the
    /// same field lives in it; one stored to another field, one an instruction keeps in its local, does not.
    #[test]
    fn a_cached_field_lives_in_its_home() {
        let pro = vec![
            Inst::Load(0, R[0]),
            Inst::Load(1, R[1]),
            Inst::Set(2, Val::C(5)),
            Inst::Load(3, R[3]),
        ];
        let body = vec![
            Inst::Bin(0, Bin::Add, Val::V(0), Val::C(1)),
            Inst::Cross {
                dst: 1,
                now: Val::V(0),
                cycles: false,
            },
            Inst::Exit(1),
        ];
        let epi = vec![
            Inst::Store(R[0], Val::V(0)),
            Inst::Store(R[1], Val::V(1)),
            Inst::Store(R[2], Val::V(2)),
            Inst::Store(R[4], Val::V(3)),
        ];
        let h = homes_of(&pro, &body, &epi, 4);
        assert_eq!(h, vec![Some(R[0]), None, Some(R[2]), None]);
    }

    /// The bits a variable's values fit in: a 32-bit field's 32, a mask's, a right shift's less the shift, the most of
    /// a loop's definitions, a sum's 64; a home's its field's whatever its definitions compute.
    #[test]
    fn the_bits_a_value_fits_in_are_its_definitions_most() {
        let pro = vec![Inst::Load(0, R[0]), Inst::Load(1, BUDGET), Inst::Load(6, R[1])];
        let body = vec![
            Inst::Bin(2, Bin::And, Val::V(1), Val::C(0xFF)),
            Inst::Bin(3, Bin::ShrU, Val::V(0), Val::C(5)),
            Inst::Bin(4, Bin::Add, Val::V(0), Val::C(1)),
            Inst::Loop(vec![
                Inst::Bin(5, Bin::ShrU, Val::V(5), Val::C(1)),
                Inst::If(Val::V(5), vec![Inst::Break(0)], vec![]),
                Inst::Set(5, Val::V(0)),
            ]),
            Inst::Bin(6, Bin::Add, Val::V(6), Val::V(4)),
            Inst::Exit(1),
        ];
        let epi = vec![Inst::Store(R[1], Val::V(6))];
        let homes = homes_of(&pro, &body, &epi, 7);
        assert_eq!(homes[6], Some(R[1]));
        let fit = fits_of(&pro, &body, &epi, 7, &homes);
        // r0 and r1 32 bits wide, the budget's slot 64
        assert_eq!(fit, vec![32, 64, 8, 27, 64, 32, 32]);
    }

    /// A guard's or of terms made where they are read leaves by a branch a term.
    #[test]
    fn a_guards_terms_branch_each() {
        let f = Func {
            nvars: 5,
            prologue: vec![Inst::Load(0, R[0]), Inst::Load(1, R[1])],
            body: vec![
                Inst::Bin(2, Bin::LtU, Val::V(0), Val::C(96)),
                Inst::Bin(3, Bin::And, Val::V(1), Val::C(6)),
                Inst::Bin(4, Bin::Or, Val::V(2), Val::V(3)),
                Inst::If(Val::V(4), vec![Inst::Exit(1)], vec![]),
                Inst::Exit(2),
            ],
            epilogue: vec![],
            ..Func::default()
        };
        let br_ifs = |l: Lowering| frag(&f, l).code.iter().filter(|&&b| b == 0x0D).count();
        assert_eq!(br_ifs(Lowering::default()), 2);
    }

    /// The epilogue's store of a field as the prologue loaded it is dropped, and then the load nobody reads.
    #[test]
    fn a_store_of_what_was_loaded_is_dropped() {
        let pro = vec![Inst::Load(0, R[0]), Inst::Load(1, R[1]), Inst::Load(2, R[2])];
        let body = vec![Inst::Bin(1, Bin::Add, Val::V(1), Val::C(1)), Inst::Exit(1)];
        let epi = vec![
            Inst::Store(R[0], Val::V(0)),
            Inst::Store(R[1], Val::V(1)),
            Inst::Store(R[2], Val::V(0)),
        ];
        let (pro, epi) = lean(pro, &body, &epi, 3);
        // r0's store of its own load goes, r1's (changed) and r2's (another field's value) stay; v2's load goes
        assert_eq!(epi, vec![Inst::Store(R[1], Val::V(1)), Inst::Store(R[2], Val::V(0))]);
        assert_eq!(pro, vec![Inst::Load(0, R[0]), Inst::Load(1, R[1])]);
    }
}
