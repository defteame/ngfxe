// SPDX-License-Identifier: MPL-2.0

//! **The IR**: one block of guest code as a small structured program over 64-bit integer variables, which every
//! executor runs or lowers one to one. What a field, the memory, an attribute or a port is comes from the guest
//! ([`crate::guest::Guest`]); the examples below are the C55x's. [`Inst::Attr`], [`Inst::Fetched`], [`Inst::Fill`],
//! [`Inst::PortRead`], [`Inst::PortWrite`], [`Inst::FarRead`], [`Inst::FarRead2`], [`Inst::FarWrite`], [`Inst::Cross`]
//! and [`Inst::Waits`] are optional guest services ([`crate::guest`]), which only the C55x's front end makes.
//!
//! - **Values** are `i64`: a constant or a variable. Every variable is defined before it is used: the builder loads
//!   every field it caches in the prologue.
//! - **State**: [`Field`]s (a register of the guest's register file, or a slot of the block's
//!   [`crate::frame::Frame`]) are loaded zero-extended and stored truncated to the field's width; the memory is reached
//!   through its fast path ([`Inst::Read`], [`Inst::Write`]), the page attributes a byte each ([`Inst::Attr`]), the I/O
//!   space through the executor's ports.
//! - **Control** is structured (wasm's shape): [`Inst::If`], [`Inst::Loop`] with [`Inst::Continue`]/[`Inst::Break`] by
//!   depth, and [`Inst::Exit`], which leaves the block through its epilogue (the write-back, the counters) at one of
//!   its exit sites ([`crate::build::ExitSite`]).
//! - **Memory** accesses are the fast path only. In a window (the C55x's internal RAM) the builder guards each one
//!   beforehand (not an MMR, a page whose attributes allow it), so a lowering is one load or store; through a soft TLB,
//!   the access names the exit site it leaves at when the translation misses ([`Acc::miss`]), before it changed
//!   anything: a precise side exit.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

pub use crate::field::{Field, W};

/// A variable.
pub type Var = u32;

/// A value: a constant or a variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Val {
    /// A constant.
    C(i64),
    /// A variable.
    V(Var),
}

/// A binary operation on `i64`s (a comparison gives 0 or 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bin {
    /// Wrapping addition.
    Add,
    /// Wrapping subtraction.
    Sub,
    /// Wrapping multiplication.
    Mul,
    /// Bitwise and.
    And,
    /// Bitwise or.
    Or,
    /// Bitwise exclusive or.
    Xor,
    /// Shift left by the second operand's low 6 bits (the builder never shifts by 64 or more).
    Shl,
    /// Logical shift right by the second operand's low 6 bits.
    ShrU,
    /// Arithmetic shift right by the second operand's low 6 bits.
    ShrS,
    /// Equal.
    Eq,
    /// Not equal.
    Ne,
    /// Signed less than.
    LtS,
    /// Unsigned less than.
    LtU,
    /// Signed less than or equal.
    LeS,
    /// Unsigned less than or equal.
    LeU,
    /// Signed greater than.
    GtS,
    /// Unsigned greater than.
    GtU,
    /// Signed greater than or equal.
    GeS,
    /// Unsigned greater than or equal.
    GeU,
}

/// A memory access's byte order, chosen per access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Order {
    /// Most significant byte first (the C55x's data words in the machine's stores).
    Be,
    /// Least significant byte first.
    Le,
}

/// A memory access ([`Inst::Read`], [`Inst::Write`]): its width (8, 16, 32 or 64 bits), its byte order and the exit
/// site it leaves at when the fast path misses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Acc {
    /// Its width.
    pub w: W,
    /// Its byte order.
    pub order: Order,
    /// Where it leaves when the fast path misses (through a soft TLB, `crate::mem::Mem::Tlb`: no entry maps the
    /// page for this access, or its alignment or the page's protection sends it to the slow path): a side exit site
    /// made before the access, with the state as the instruction found it. 0 for none: a window's access, guarded
    /// beforehand (the C55x's), or, of a guest with a soft TLB, one to the run's memory itself, asked of no entry (its
    /// address is the offset there, masked to the memory and aligned to the access).
    pub miss: u16,
}

impl Acc {
    /// A big-endian 16-bit access with no miss: the C55x's data word.
    pub const BE16: Acc = Acc {
        w: W::B16,
        order: Order::Be,
        miss: 0,
    };

    /// An access of width `w` in byte order `order` that leaves at exit site `miss` when the fast path misses.
    #[must_use]
    pub const fn new(w: W, order: Order, miss: u16) -> Acc {
        Acc { w, order, miss }
    }

    /// Its width in bytes.
    #[must_use]
    pub const fn bytes(self) -> u32 {
        self.w.bytes()
    }
}

/// A unary operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Un {
    /// Sign-extend from the low `n` bits (1–64).
    Sext(u8),
    /// Keep the low `n` bits (1–64).
    Zext(u8),
    /// 0 or 1: the value is 0.
    Eqz,
    /// The low 16 bits reversed (bit-reversed addressing).
    Rev16,
    /// The leading zeros of the 64-bit value (64 for 0).
    Clz,
    /// The ones of the 64-bit value.
    Popcnt,
}

/// One instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inst {
    /// `dst = a`.
    Set(Var, Val),
    /// `dst = a op b`.
    Bin(Var, Bin, Val, Val),
    /// `dst = op a`.
    Un(Var, Un, Val),
    /// `dst = if c != 0 { a } else { b }`.
    Select(Var, Val, Val, Val),
    /// A field, zero-extended from its width.
    Load(Var, Field),
    /// A field takes the value's low bits (its width's).
    Store(Field, Val),
    /// The memory's unit at the address through the fast path ([`Acc`]), zero-extended. The C55x's data word is
    /// `Acc::BE16`.
    Read(Var, Val, Acc),
    /// Writes the value's low bits (the access's width) at the address, through the fast path.
    Write(Val, Val, Acc),
    /// The attributes at the index, modulo the length of the guest's attribute table ([`crate::guest::Guest::ATTR`]):
    /// the C55x's granule of 32 words of its internal RAM.
    Attr(Var, Val),
    /// Reads the I/O port ([`crate::guest::Guest::port_read`]): `dst` the value, `ok` the access's code
    /// ([`crate::exec::Access::code`]).
    PortRead {
        /// The value read.
        dst: Var,
        /// What the access did.
        ok: Var,
        /// The port.
        port: Val,
        /// The instruction's address (the access's origin).
        at: u32,
    },
    /// Reads a unit outside the fast path's memory through the guest's ports ([`crate::guest::Guest::far_read`]: the
    /// C55x's data word at a 23-bit address): `dst` the value, `ok` the access's code.
    FarRead {
        /// The value read.
        dst: Var,
        /// What the access did.
        ok: Var,
        /// The word address.
        word: Val,
        /// The instruction's address (the access's origin).
        at: u32,
    },
    /// Reads two units outside the fast path's memory in one access through the guest's ports
    /// ([`crate::guest::Guest::far_read2`]: the C55x's long word at a 23-bit address, its most significant word there
    /// and its least at the address with bit 0 flipped, both checked before either is read): `dst` the value, the first
    /// unit in the high half, `ok` the access's code.
    FarRead2 {
        /// The value read (32 bits).
        dst: Var,
        /// What the access did.
        ok: Var,
        /// The first unit's address.
        word: Val,
        /// The instruction's address (the access's origin).
        at: u32,
    },
    /// Writes a unit outside the fast path's memory through the guest's ports ([`crate::guest::Guest::far_write`]: the
    /// C55x's data word at a 23-bit address, refused where the write could meet decoded code or would be more than a
    /// plain store): `ok` what the access did ([`crate::exec::Access::code`]).
    FarWrite {
        /// What the access did.
        ok: Var,
        /// The unit's address.
        word: Val,
        /// The value.
        value: Val,
        /// The instruction's address (the access's origin).
        at: u32,
    },
    /// Writes the I/O value at the port ([`crate::guest::Guest::port_write`]): `ok` what the access did
    /// ([`crate::exec::Access::code`]).
    PortWrite {
        /// What the access did.
        ok: Var,
        /// The port.
        port: Val,
        /// The value.
        value: Val,
        /// The instruction's address (the access's origin).
        at: u32,
    },
    /// 1 when the instruction cache's block `block` holds tag `tag` with every line of `lines` valid (bit `n` for line
    /// `n`), else 0: read from the frame's mirror of the cache ([`crate::guest::Guest::MIRROR`]; the C55x's
    /// `ngfxe_cpu_c55x::icache`).
    Fetched {
        /// 0 or 1.
        dst: Var,
        /// The cache block (program address bits 11–4).
        block: u8,
        /// Its tag (bits 23–12).
        tag: u16,
        /// Its lines the fetch takes.
        lines: u8,
    },
    /// 1 when word `index` of the frame's mirror ([`crate::guest::Guest::MIRROR`], modulo its length) is `word`, else
    /// 0: the guest's model has nothing to do for what the word stands for (a cache line held, an address translated).
    Mirrored {
        /// 0 or 1.
        dst: Var,
        /// The word's index.
        index: Val,
        /// What it is compared with.
        word: Val,
    },
    /// Asks the guest's model beside the code ([`crate::guest::Guest::ask`], over the frame and the run's ports): `dst`
    /// what it answers. It can change the mirror, no register and no memory; a front end makes it past every guard of
    /// its instruction.
    Ask {
        /// The answer.
        dst: Var,
        /// The question's first operand.
        a: Val,
        /// The second.
        b: Val,
        /// A constant the guest's front end and its model agree on.
        what: u32,
    },
    /// An instruction's fetch of program bytes `[lo, hi)` through the instruction cache, its misses filled
    /// ([`crate::guest::Guest::fill`]: the C55x's `ngfxe_cpu_c55x::icache::fetch_lines` over the frame's mirror, at the
    /// bus's burst and fill cost; the fills are counted in the frame for the dispatcher to hand back to the core).
    /// `dst`: the cycles the fetch adds, or −1 where the ports refused a fill (nothing done; the interpreter runs the
    /// instruction). Made at a bundle's commit, past its guards, only where the bundle has no other waits.
    Fill {
        /// The cycles, or −1.
        dst: Var,
        /// The bundle's first program byte.
        lo: u32,
        /// Its end.
        hi: u32,
        /// The cache frozen (CAFRZ, the key's): a miss served, nothing kept.
        frozen: bool,
    },
    /// The machine's step crossed inside a block ([`crate::exec::cross_in`]), before an I/O instruction past the
    /// block's first (the C55x's single repeat's iterations, another page's word read past the block's first bundle):
    /// `dst` 1 when the budget's counter `now` is below the frame's edge ([`crate::frame::Head::edge`]) or once the run
    /// crossed the step there ([`crate::guest::Guest::cross_past`]); else 0, and the block leaves before the
    /// instruction.
    Cross {
        /// 0 or 1.
        dst: Var,
        /// The budget's counter now.
        now: Val,
        /// The budget counts cycles (the machine's time: a step may be crossed).
        cycles: bool,
    },
    /// The waits a bundle's bus access met, taken from the guest's ports in the block
    /// ([`crate::guest::Guest::waits`]: the C55x's waited end, which then goes on as any end): `dst` the cycles they
    /// add, rounded as the core rounds a bundle's, or -1 with nothing taken where the bus wants the core back (the block
    /// leaves as without it).
    Waits {
        /// The cycles, or -1.
        dst: Var,
    },
    /// A coprocessor's operation ([`crate::guest::Guest::copr`]; the C55x's `copr()`, TI's hardware extensions): the
    /// guest's coprocessor runs operation `op` (a constant the guest's front end and helper agree on) on `a`, `b` and
    /// `c`; `dst` and `dst2` are its two results, `ok` what it did ([`crate::exec::Access::code`]: 0 refused with
    /// nothing done, 1 done). Its effect is the coprocessor's own state, which no other instruction reads; a front end
    /// makes it past every guard of its instruction, before any of its writes.
    #[cfg(feature = "copr")]
    Copr {
        /// The first result.
        dst: Var,
        /// The second.
        dst2: Var,
        /// What it did.
        ok: Var,
        /// The operation, the guest's constant.
        op: u32,
        /// Its first operand.
        a: Val,
        /// Its second.
        b: Val,
        /// Its third.
        c: Val,
    },
    /// `if c != 0 { then } else { otherwise }`.
    If(Val, Vec<Inst>, Vec<Inst>),
    /// A loop: its body runs again at its end and at a `Continue(0)`; `Break(0)` leaves it.
    Loop(Vec<Inst>),
    /// Back to the head of the `d`-th enclosing loop (0 the innermost).
    Continue(u32),
    /// Out of the `d`-th enclosing loop.
    Break(u32),
    /// Leaves the block at exit site `n`: the epilogue runs, the block returns `n`.
    Exit(u16),
}

/// A block's code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Func {
    /// How many variables.
    pub nvars: u32,
    /// Runs first: every cached field's load.
    pub prologue: Vec<Inst>,
    /// The block's instructions (the C55x's bundles).
    pub body: Vec<Inst>,
    /// Runs at every exit: the cached fields written back, the counters.
    pub epilogue: Vec<Inst>,
    /// Resume points: indices into [`Func::body`]'s top-level instructions where a run may begin after the
    /// prologue; entry `n` (the frame's `entry`, 1-based; 0 the start) is at `resumes[n - 1]`. Nothing defined in the
    /// body before a resume point is used after it, but what the prologue defines (the builder checks). An executor
    /// without them ([`crate::exec::Caps::resumes`]) runs entry 0 only.
    pub resumes: Vec<u32>,
    /// Chain points: the exit sites, ascending, whose successor a linking executor ([`crate::exec::Caps::chains`])
    /// may enter from the block's own code; chain point `k` is `chains[k]` (its link, [`crate::exec::Link`]). A block
    /// with no I/O has them at its ends (a computed pc's end once the pc is written). A block with I/O has them only
    /// under the C55x's `front::IoMode::FirstBundle` (its port accesses in its first bundle alone, another page's
    /// words past it with the step crossed first), and not at the ends a waited access leaves by for the dispatcher (it
    /// counts the waits and asks the bus after them: always, but where the block takes the waits itself, `Inst::Waits`,
    /// and the bus does not want the core back); otherwise none (the dispatcher holds its successors to the step's
    /// edge).
    pub chains: Vec<u16>,
    /// The frame's counter the run's budget counts ([`crate::frame::STEPS`] or [`crate::frame::CYCLES`]): what a chain
    /// point checks against [`crate::frame::Head::budget`].
    pub unit: u8,
    /// Its instructions that are not here: a bare block's, whose code its executor keeps ([`Func::bare`]).
    pub left: u32,
}

impl Func {
    /// All of it but its instructions, whose number it tells ([`Func::left`]).
    #[must_use]
    pub fn bare(&self) -> Func {
        Func {
            nvars: self.nvars,
            resumes: self.resumes.clone(),
            chains: self.chains.clone(),
            unit: self.unit,
            left: u32::try_from(self.size()).unwrap_or(u32::MAX),
            ..Func::default()
        }
    }

    /// The instruction count, recursively, those of a bare block's among them ([`Func::left`]).
    #[must_use]
    pub fn size(&self) -> usize {
        fn n(v: &[Inst]) -> usize {
            v.iter()
                .map(|i| match i {
                    Inst::If(_, a, b) => 1 + n(a) + n(b),
                    Inst::Loop(b) => 1 + n(b),
                    _ => 1,
                })
                .sum()
        }
        n(&self.prologue) + n(&self.body) + n(&self.epilogue) + self.left as usize
    }
}

/// What an instruction defines and reads, for every pass and lowering: its own operands and results (shallow: an
/// [`Inst::If`]'s condition, not its arms'); [`Inst::walk`] and the deep forms cover arms and bodies.
impl Inst {
    /// Calls `f` with every variable it defines itself, in order (a port's or a far word's read: `dst`, then `ok`);
    /// none for a store, a write, a structure or a jump.
    pub fn for_each_def(&self, mut f: impl FnMut(Var)) {
        match self {
            Inst::Set(d, _)
            | Inst::Bin(d, ..)
            | Inst::Un(d, ..)
            | Inst::Select(d, ..)
            | Inst::Load(d, _)
            | Inst::Read(d, ..)
            | Inst::Attr(d, _)
            | Inst::Fetched { dst: d, .. }
            | Inst::Mirrored { dst: d, .. }
            | Inst::Ask { dst: d, .. }
            | Inst::Fill { dst: d, .. }
            | Inst::Cross { dst: d, .. }
            | Inst::Waits { dst: d }
            | Inst::FarWrite { ok: d, .. }
            | Inst::PortWrite { ok: d, .. } => f(*d),
            Inst::PortRead { dst, ok, .. } | Inst::FarRead { dst, ok, .. } | Inst::FarRead2 { dst, ok, .. } => {
                f(*dst);
                f(*ok);
            }
            #[cfg(feature = "copr")]
            Inst::Copr { dst, dst2, ok, .. } => {
                f(*dst);
                f(*dst2);
                f(*ok);
            }
            Inst::Store(..)
            | Inst::Write(..)
            | Inst::If(..)
            | Inst::Loop(_)
            | Inst::Continue(_)
            | Inst::Break(_)
            | Inst::Exit(_) => {}
        }
    }

    /// Calls `f` with every variable it reads itself, in its operands' order (a select's condition first, a write's
    /// address before its value, a port write's port before its value; an `If`'s condition, not its arms' reads).
    pub fn for_each_use(&self, mut f: impl FnMut(Var)) {
        let mut v = |a: &Val| {
            if let Val::V(x) = a {
                f(*x);
            }
        };
        match self {
            Inst::Set(_, a)
            | Inst::Un(_, _, a)
            | Inst::Store(_, a)
            | Inst::Read(_, a, _)
            | Inst::Attr(_, a)
            | Inst::PortRead { port: a, .. }
            | Inst::FarRead { word: a, .. }
            | Inst::FarRead2 { word: a, .. }
            | Inst::Cross { now: a, .. }
            | Inst::If(a, ..) => v(a),
            Inst::Bin(_, _, a, b)
            | Inst::Write(a, b, _)
            | Inst::PortWrite { port: a, value: b, .. }
            | Inst::Mirrored { index: a, word: b, .. }
            | Inst::Ask { a, b, .. }
            | Inst::FarWrite { word: a, value: b, .. } => {
                v(a);
                v(b);
            }
            Inst::Select(_, c, a, b) => {
                v(c);
                v(a);
                v(b);
            }
            #[cfg(feature = "copr")]
            Inst::Copr { a, b, c, .. } => {
                v(a);
                v(b);
                v(c);
            }
            Inst::Load(..)
            | Inst::Fetched { .. }
            | Inst::Fill { .. }
            | Inst::Waits { .. }
            | Inst::Loop(_)
            | Inst::Continue(_)
            | Inst::Break(_)
            | Inst::Exit(_) => {}
        }
    }

    /// Calls `f` with every operand it reads itself, a constant's too, to change in place — the operands
    /// [`Inst::for_each_use`] reads, in its order.
    pub fn for_each_use_mut(&mut self, mut f: impl FnMut(&mut Val)) {
        match self {
            Inst::Set(_, a)
            | Inst::Un(_, _, a)
            | Inst::Store(_, a)
            | Inst::Read(_, a, _)
            | Inst::Attr(_, a)
            | Inst::PortRead { port: a, .. }
            | Inst::FarRead { word: a, .. }
            | Inst::FarRead2 { word: a, .. }
            | Inst::Cross { now: a, .. }
            | Inst::If(a, ..) => f(a),
            Inst::Bin(_, _, a, b)
            | Inst::Write(a, b, _)
            | Inst::PortWrite { port: a, value: b, .. }
            | Inst::Mirrored { index: a, word: b, .. }
            | Inst::Ask { a, b, .. }
            | Inst::FarWrite { word: a, value: b, .. } => {
                f(a);
                f(b);
            }
            Inst::Select(_, c, a, b) => {
                f(c);
                f(a);
                f(b);
            }
            #[cfg(feature = "copr")]
            Inst::Copr { a, b, c, .. } => {
                f(a);
                f(b);
                f(c);
            }
            Inst::Load(..)
            | Inst::Fetched { .. }
            | Inst::Fill { .. }
            | Inst::Waits { .. }
            | Inst::Loop(_)
            | Inst::Continue(_)
            | Inst::Break(_)
            | Inst::Exit(_) => {}
        }
    }

    /// Its variable, when it is a pure definition: nothing but the variable changes, so a pass may drop it when
    /// nothing reads the variable. A memory read that may leave at its miss ([`Acc::miss`]), a fill, a question to the
    /// guest's model, a port access and the step crossed are not.
    #[must_use]
    pub const fn pure_def(&self) -> Option<Var> {
        match self {
            Inst::Set(d, _)
            | Inst::Bin(d, ..)
            | Inst::Un(d, ..)
            | Inst::Select(d, ..)
            | Inst::Load(d, _)
            | Inst::Attr(d, _)
            | Inst::Mirrored { dst: d, .. }
            | Inst::Fetched { dst: d, .. } => Some(*d),
            Inst::Read(d, _, acc) if acc.miss == 0 => Some(*d),
            _ => None,
        }
    }

    /// The lists of instructions it holds: an `If`'s arms (the one taken when its condition holds first), a loop's
    /// body; none for any other.
    pub fn arms<'a>(&'a self) -> impl Iterator<Item = &'a [Inst]> + use<'a> {
        let (lists, n): ([&'a [Inst]; 2], usize) = match self {
            Inst::If(_, a, b) => ([a, b], 2),
            Inst::Loop(b) => ([b, &[]], 1),
            _ => ([&[], &[]], 0),
        };
        lists.into_iter().take(n)
    }

    /// Calls `f` with it and then, depth first, with every instruction of its arms and body ([`Inst::arms`]' order).
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Inst)) {
        f(self);
        for arm in self.arms() {
            for y in arm {
                y.walk(f);
            }
        }
    }

    /// Calls `f` with every variable it defines, its arms' and body's too ([`Inst::walk`]'s order).
    pub fn for_each_def_deep(&self, mut f: impl FnMut(Var)) {
        self.walk(&mut |y| y.for_each_def(&mut f));
    }

    /// Calls `f` with every variable it reads, its arms' and body's too ([`Inst::walk`]'s order).
    pub fn for_each_use_deep(&self, mut f: impl FnMut(Var)) {
        self.walk(&mut |y| y.for_each_use(&mut f));
    }
}

/// Evaluates a binary operation (the builder's folding; every executor's semantics).
#[must_use]
pub const fn fold_bin(op: Bin, a: i64, b: i64) -> i64 {
    let (ua, ub) = (a as u64, b as u64);
    match op {
        Bin::Add => a.wrapping_add(b),
        Bin::Sub => a.wrapping_sub(b),
        Bin::Mul => a.wrapping_mul(b),
        Bin::And => a & b,
        Bin::Or => a | b,
        Bin::Xor => a ^ b,
        Bin::Shl => (ua << (ub & 63)) as i64,
        Bin::ShrU => (ua >> (ub & 63)) as i64,
        Bin::ShrS => a >> (ub & 63),
        Bin::Eq => (a == b) as i64,
        Bin::Ne => (a != b) as i64,
        Bin::LtS => (a < b) as i64,
        Bin::LtU => (ua < ub) as i64,
        Bin::LeS => (a <= b) as i64,
        Bin::LeU => (ua <= ub) as i64,
        Bin::GtS => (a > b) as i64,
        Bin::GtU => (ua > ub) as i64,
        Bin::GeS => (a >= b) as i64,
        Bin::GeU => (ua >= ub) as i64,
    }
}

/// Evaluates a unary operation.
#[must_use]
pub const fn fold_un(op: Un, a: i64) -> i64 {
    match op {
        Un::Sext(n) => {
            if n >= 64 || n == 0 {
                a
            } else {
                let s = 64 - n as u32;
                (a << s) >> s
            }
        }
        Un::Zext(n) => {
            if n >= 64 {
                a
            } else {
                a & ((1i64 << n) - 1)
            }
        }
        Un::Eqz => (a == 0) as i64,
        Un::Rev16 => (a as u16).reverse_bits() as i64,
        Un::Clz => (a as u64).leading_zeros() as i64,
        Un::Popcnt => (a as u64).count_ones() as i64,
    }
}

/// The function as text (diagnostics).
#[must_use]
pub fn dump(f: &Func) -> String {
    fn val(v: &Val) -> String {
        match v {
            Val::C(c) => alloc::format!("{c:#x}"),
            Val::V(x) => alloc::format!("v{x}"),
        }
    }
    fn go(out: &mut String, xs: &[Inst], depth: usize) {
        for x in xs {
            let pad = "  ".repeat(depth);
            match x {
                Inst::If(c, t, e) => {
                    let _ = writeln!(out, "{pad}if {} {{", val(c));
                    go(out, t, depth + 1);
                    let _ = writeln!(out, "{pad}}} else {{");
                    go(out, e, depth + 1);
                    let _ = writeln!(out, "{pad}}}");
                }
                Inst::Loop(b) => {
                    let _ = writeln!(out, "{pad}loop {{");
                    go(out, b, depth + 1);
                    let _ = writeln!(out, "{pad}}}");
                }
                other => {
                    let _ = writeln!(out, "{pad}{other:?}");
                }
            }
        }
    }
    let mut s = String::from("prologue:\n");
    go(&mut s, &f.prologue, 1);
    s.push_str("body:\n");
    go(&mut s, &f.body, 1);
    s.push_str("epilogue:\n");
    go(&mut s, &f.epilogue, 1);
    s
}

#[cfg(test)]
mod tests {
    use super::{Acc, Bin, Field, Inst, Order, Un, Val, Var, W, fold_bin, fold_un};
    use alloc::vec;
    use alloc::vec::Vec;

    /// Every kind of instruction, with the variables it defines and reads itself, in order.
    fn every_kind() -> Vec<(Inst, Vec<Var>, Vec<Var>)> {
        let miss = Acc::new(W::B32, Order::Le, 3);
        vec![
            (Inst::Set(1, Val::V(2)), vec![1], vec![2]),
            (Inst::Bin(1, Bin::Add, Val::V(2), Val::V(3)), vec![1], vec![2, 3]),
            (Inst::Un(1, Un::Eqz, Val::V(2)), vec![1], vec![2]),
            (Inst::Select(1, Val::V(2), Val::V(3), Val::V(4)), vec![1], vec![2, 3, 4]),
            (Inst::Load(1, Field::new(0)), vec![1], vec![]),
            (Inst::Store(Field::new(0), Val::V(2)), vec![], vec![2]),
            (Inst::Read(1, Val::V(2), miss), vec![1], vec![2]),
            (Inst::Write(Val::V(2), Val::V(3), Acc::BE16), vec![], vec![2, 3]),
            (Inst::Attr(1, Val::V(2)), vec![1], vec![2]),
            (
                Inst::PortRead {
                    dst: 1,
                    ok: 5,
                    port: Val::V(2),
                    at: 0,
                },
                vec![1, 5],
                vec![2],
            ),
            (
                Inst::FarRead {
                    dst: 1,
                    ok: 5,
                    word: Val::V(2),
                    at: 0,
                },
                vec![1, 5],
                vec![2],
            ),
            (
                Inst::FarRead2 {
                    dst: 1,
                    ok: 5,
                    word: Val::V(2),
                    at: 0,
                },
                vec![1, 5],
                vec![2],
            ),
            (
                Inst::PortWrite {
                    ok: 5,
                    port: Val::V(2),
                    value: Val::V(3),
                    at: 0,
                },
                vec![5],
                vec![2, 3],
            ),
            (
                Inst::Fetched {
                    dst: 1,
                    block: 0,
                    tag: 0,
                    lines: 1,
                },
                vec![1],
                vec![],
            ),
            (
                Inst::Fill {
                    dst: 1,
                    lo: 0,
                    hi: 2,
                    frozen: false,
                },
                vec![1],
                vec![],
            ),
            (
                Inst::Cross {
                    dst: 1,
                    now: Val::V(2),
                    cycles: true,
                },
                vec![1],
                vec![2],
            ),
            (Inst::Waits { dst: 1 }, vec![1], vec![]),
            (
                Inst::Mirrored {
                    dst: 1,
                    index: Val::V(2),
                    word: Val::V(3),
                },
                vec![1],
                vec![2, 3],
            ),
            (
                Inst::Ask {
                    dst: 1,
                    a: Val::V(2),
                    b: Val::V(3),
                    what: 4,
                },
                vec![1],
                vec![2, 3],
            ),
            (
                Inst::FarWrite {
                    ok: 5,
                    word: Val::V(2),
                    value: Val::V(3),
                    at: 0,
                },
                vec![5],
                vec![2, 3],
            ),
            (
                Inst::If(Val::V(2), vec![Inst::Set(6, Val::V(7))], vec![Inst::Exit(1)]),
                vec![],
                vec![2],
            ),
            (
                Inst::Loop(vec![Inst::Set(6, Val::V(7)), Inst::Break(0)]),
                vec![],
                vec![],
            ),
            (Inst::Continue(0), vec![], vec![]),
            (Inst::Break(0), vec![], vec![]),
            (Inst::Exit(1), vec![], vec![]),
        ]
    }

    /// An instruction's own definitions and reads, the shared and the mutable visit of its operands alike.
    #[test]
    fn each_kind_defines_and_reads_its_own_operands() {
        for (mut x, defs, uses) in every_kind() {
            let (mut d, mut u, mut m) = (Vec::new(), Vec::new(), Vec::new());
            x.for_each_def(|v| d.push(v));
            x.for_each_use(|v| u.push(v));
            x.for_each_use_mut(|a| {
                if let Val::V(v) = *a {
                    m.push(v);
                }
            });
            assert_eq!((d, &u), (defs, &uses), "{x:?}");
            assert_eq!(m, uses, "{x:?}");
        }
    }

    /// The coprocessor's operation: its two results and its code, in order; its three operands, in order; never a pure
    /// definition (its effect is the coprocessor's state).
    #[cfg(feature = "copr")]
    #[test]
    fn a_coprocessor_operation_defines_three_and_reads_three() {
        let mut x = Inst::Copr {
            dst: 1,
            dst2: 4,
            ok: 5,
            op: 0x2D,
            a: Val::V(2),
            b: Val::C(7),
            c: Val::V(3),
        };
        let (mut d, mut u, mut m) = (Vec::new(), Vec::new(), Vec::new());
        x.for_each_def(|v| d.push(v));
        x.for_each_use(|v| u.push(v));
        x.for_each_use_mut(|a| m.push(*a));
        assert_eq!((d, u), (vec![1, 4, 5], vec![2, 3]));
        assert_eq!(m, vec![Val::V(2), Val::C(7), Val::V(3)]);
        assert_eq!(x.pure_def(), None);
    }

    /// A pure definition: its variable; a read that may leave, a port's access, a fill, a
    /// question, a crossing and a store not.
    #[test]
    fn a_pure_definition_changes_its_variable_alone() {
        let pure: Vec<Option<Var>> = every_kind().iter().map(|(x, ..)| x.pure_def()).collect();
        let want = [
            Some(1),
            Some(1),
            Some(1),
            Some(1),
            Some(1),
            None,
            None,
            None,
            Some(1),
            None,
            None,
            None,
            None,
            Some(1),
            None,
            None,
            None,
            Some(1),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        assert_eq!(pure, want);
        assert_eq!(Inst::Read(4, Val::C(0), Acc::BE16).pure_def(), Some(4));
    }

    /// The walk: the instruction, then its arms' and body's, depth first, the taken arm first.
    #[test]
    fn the_walk_goes_depth_first() {
        let x = Inst::If(
            Val::V(0),
            vec![
                Inst::Loop(vec![Inst::Set(1, Val::C(1)), Inst::Break(0)]),
                Inst::Set(2, Val::C(2)),
            ],
            vec![Inst::Set(3, Val::C(3))],
        );
        let mut seen = Vec::new();
        x.walk(&mut |y| seen.push(core::mem::discriminant(y)));
        let kinds: Vec<_> = [
            &x,
            &Inst::Loop(vec![]),
            &Inst::Set(0, Val::C(0)),
            &Inst::Break(0),
            &Inst::Set(0, Val::C(0)),
            &Inst::Set(0, Val::C(0)),
        ]
        .iter()
        .map(|y| core::mem::discriminant(*y))
        .collect();
        assert_eq!(seen, kinds);
        let mut defs = Vec::new();
        x.walk(&mut |y| y.for_each_def(|v| defs.push(v)));
        assert_eq!(defs, vec![1, 2, 3]);
        let (mut deep_defs, mut deep_uses) = (Vec::new(), Vec::new());
        x.for_each_def_deep(|v| deep_defs.push(v));
        x.for_each_use_deep(|v| deep_uses.push(v));
        assert_eq!((deep_defs, deep_uses), (defs, vec![0]));
        assert_eq!(x.arms().count(), 2);
        assert_eq!(Inst::Exit(0).arms().count(), 0);
    }

    #[test]
    fn folding_is_wrapping_and_masks_shift_counts() {
        assert_eq!(fold_bin(Bin::Add, i64::MAX, 1), i64::MIN);
        assert_eq!(fold_bin(Bin::Shl, 1, 65), 2);
        assert_eq!(fold_bin(Bin::ShrU, -1, 60), 0xF);
        assert_eq!(fold_bin(Bin::ShrS, -16, 2), -4);
        assert_eq!(fold_bin(Bin::LtU, -1, 0), 0);
        assert_eq!(fold_bin(Bin::LtS, -1, 0), 1);
    }

    #[test]
    fn extensions_and_reversal() {
        assert_eq!(fold_un(Un::Sext(16), 0x8000), -0x8000);
        assert_eq!(fold_un(Un::Sext(40), 0xFF_FFFF_FFFF), -1);
        assert_eq!(fold_un(Un::Zext(16), -1), 0xFFFF);
        assert_eq!(fold_un(Un::Zext(64), -1), -1);
        assert_eq!(fold_un(Un::Rev16, 0x0001), 0x8000);
        assert_eq!(fold_un(Un::Eqz, 0), 1);
    }
}
