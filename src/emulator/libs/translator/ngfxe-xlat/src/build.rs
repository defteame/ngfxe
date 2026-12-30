// SPDX-License-Identifier: MPL-2.0

//! **The builder**: the front end's semantics write IR through it as ordinary code over [`Val`]s. Constants fold at
//! translation time (the modes the block is specialised under, the operand fields, registers a bundle just loaded with
//! a constant); the rest becomes instructions.
//!
//! - **The register cache**: a field the block touches gets a variable, loaded in the prologue (so it is defined on
//!   every path) and written back in the epilogue if the block writes it. A field's constant value is remembered along
//!   straight-line code and forgotten at a join.
//! - **Exits**: a side exit leaves at a bundle's start with the variables as the bundle found them. Each bundle's
//!   semantics form every address and check every guard before they write any variable or memory (the commit rule), so
//!   an exit needs no undo. Each exit is its own site ([`ExitSite`]): its kind, its pc and the key fields' values known
//!   at translation, which let the dispatcher link it to the next block with no lookup. The counters (bundles,
//!   instructions, cycles) are variables plus a straight-line part known at translation, materialised at each exit and
//!   each loop iteration.
//! - **Checkpoints**: a bundle the front end cannot translate rolls the builder back to the bundle's start, and the
//!   block ends there.
//!
//! A *bundle* is a guest's step, what its interpreter runs as one (the C55x's bundle of up to two instructions, an ARM
//! instruction): the unit an exit leaves at and the budget counts.
//!
//! **Generic** over the guest `G` ([`Guest`]: the pc an exit writes, the budget, the counters, which fields a block may
//! write) and its field count `N` (`G::FIELDS.len()`; the register cache is a fixed array, copied at every
//! checkpoint): the C55x's `Builder<C55x, 88>`.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::marker::PhantomData;

use crate::field::Field;
use crate::forward::{Comes, Facts};
use crate::frame::{CYCLES, INSTR, NCTR, STEPS};
use crate::guest::Guest;
use crate::ir::{Acc, Bin, Func, Inst, Un, Val, Var, fold_bin, fold_un};

/// A cached field: its variable, whether the block writes it, its value when known, and the variable written once
/// whose value it holds ([`Builder::forward`]).
#[derive(Clone, Copy, Debug)]
struct Cached {
    var: Var,
    dirty: bool,
    known: Option<i64>,
    held: Option<Var>,
}

/// A rollback point ([`Builder::checkpoint`]).
#[derive(Clone)]
pub struct Checkpoint<const N: usize> {
    wlog: usize,
    loops: u32,
    loop_marks: usize,
    loop_writes: usize,
    depth: usize,
    len: usize,
    /// Not in a caller's frame, which may hold several of these.
    cache: Box<[Option<Cached>; N]>,
    pend: [i64; NCTR],
    checks: usize,
    exits: usize,
    resumes: usize,
    fetch_checked: usize,
}

/// Why a bundle cannot be translated (a reason the diagnostics count).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Untranslatable(pub &'static str);

/// A front end's result, or why the interpreter takes the bundle.
pub type Translated<T> = Result<T, Untranslatable>;

/// The refusal for `why`.
#[must_use]
pub const fn no(why: &'static str) -> Untranslatable {
    Untranslatable(why)
}

/// How a block leaves at an exit site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExitKind {
    /// Not the variant the state asks for: an entry check failed, nothing ran (site 0 of every block).
    Variant,
    /// The block ran to its end, or to a flow change it does not follow: the next bundle is any executor's.
    End,
    /// The block ended after a bundle that changed what a block's entry is checked by (INTM cleared): the next
    /// boundary is the dispatcher's to judge, never a link's.
    Recheck,
    /// A guard failed: the interpreter runs the bundle at the exit's pc.
    Side,
}

/// An exit site: how it leaves, where to, and the key fields' values known there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitSite {
    /// How the block leaves there.
    pub kind: ExitKind,
    /// The pc it leaves with, when it is a constant.
    pub pc: Option<u32>,
    /// The key fields' values known there, in [`Builder::new`]'s order.
    pub known: Vec<Option<i64>>,
    /// The counters' straight-line part there ([`Head::counters`](crate::frame::Head::counters)). The dispatcher adds
    /// it and writes [`ExitSite::pc`], so an exit is a bare jump.
    pub counts: [i64; NCTR],
    /// Where the side exit's guard was made (the frontend's source line: a diagnostic,
    /// `front::FrontOptions::split_guards`).
    pub why: Option<&'static core::panic::Location<'static>>,
    /// The key fields the block wrote before it (bit `i` the `i`-th of [`Builder::new`]'s list): the others hold their
    /// entry values there, known only as far as the block's code depended on them ([`Builder::deps`]).
    pub written: u32,
}

/// The block under construction, of guest `G` with `N` fields.
pub struct Builder<G: Guest, const N: usize> {
    nvars: u32,
    prologue: Vec<Inst>,
    /// The insertion stack: the body, then each open `If` arm or `Loop` body.
    stack: Vec<Vec<Inst>>,
    cache: [Option<Cached>; N],
    /// The counters' variables, and what straight-line code has added since they were last materialised.
    ctr: [Var; NCTR],
    pend: [i64; NCTR],
    /// The budget's variable (loaded from the frame).
    pub budget: Var,
    /// Loops open, for `Continue`/`Break` depths.
    pub loops: u32,
    /// Every field written, in order (a construct forgets what its arms or body wrote).
    wlog: Vec<Field>,
    /// The open loops' marks in `wlog`.
    loop_marks: Vec<usize>,
    /// The fields each open loop's body writes (from its dry run): none of their entry values may be taken as a
    /// constant inside the loop.
    loop_writes: Vec<Vec<Field>>,
    /// The fields the code takes as constants, checked at entry (site 0).
    checks: Vec<(Field, i64)>,
    /// The exit sites so far (site 0, the entry checks', first).
    exits: Vec<ExitSite>,
    /// The key fields an exit records.
    key_fields: &'static [Field],
    /// Where the next side exit's guard was made ([`ExitSite::why`]).
    pub why_next: Option<&'static core::panic::Location<'static>>,
    /// The resume points so far.
    resumes: Vec<ResumeMark<N>>,
    /// Each field's bits whose known value the translation consulted ([`Builder::deps`]).
    deps: [core::cell::Cell<u64>; N],
    /// Whether the finished code is cleaned up ([`crate::opt::clean`]).
    pub clean: bool,
    /// Whether the clean-up applies its width rules too ([`crate::opt::clean`]'s `widths_too`).
    pub widths: bool,
    /// Whether the builder follows its values: a field written is read as the value written, and what the values'
    /// bounds make redundant is never written down (`crate::forward`). Set before the block's first instruction.
    pub forward: bool,
    /// What it knows of them.
    facts: Facts,
    /// The cache blocks checked so far at the body's top level: block, tag and lines; the check's position; the last
    /// position a later fetch relied on it (a resume point between the two has the dispatcher check it,
    /// [`ResumeMark::fetched`]); whether later bundles may still rely on it (not after a fill in the block).
    pub fetch_checked: Vec<(u8, u16, u8, usize, usize, bool)>,
    guest: PhantomData<G>,
}

/// A resume point as recorded ([`Builder::resume_point`]): where a run may begin, and what the code from there
/// assumes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeMark<const N: usize> {
    /// Its index among the body's top-level instructions (the entry checks not counted).
    pub at: usize,
    /// The counters' straight-line part there: what the bundles before it ran, which a run from there did not.
    pub counts: [i64; NCTR],
    /// The field values the code from there takes as known (checked by the dispatcher before entering).
    pub known: [Option<i64>; N],
    /// The fields the bundles before it wrote (an entry check of one is not the code's from there).
    pub dirty: [bool; N],
    /// The cache blocks (block, tag, lines) the code from there relies on an earlier check for
    /// ([`Builder::fetch_checked`]); the dispatcher checks them before entering (set by [`Builder::finish`]).
    pub fetched: Vec<(u8, u16, u8)>,
}

impl<G: Guest, const N: usize> Builder<G, N> {
    /// A builder for a block whose exits record the known values of `key_fields`.
    ///
    /// # Panics
    /// Where `N` is not the guest's field count (a guest's bug).
    #[must_use]
    pub fn new(key_fields: &'static [Field]) -> Builder<G, N> {
        const {
            assert!(
                N == G::FIELDS.len() && N <= 256,
                "a builder's field count is its guest's"
            )
        };
        let mut b = Builder {
            nvars: 0,
            prologue: Vec::new(),
            stack: alloc::vec![Vec::new()],
            cache: [None; N],
            ctr: [0; NCTR],
            pend: [0; NCTR],
            budget: 0,
            loops: 0,
            wlog: Vec::new(),
            loop_marks: Vec::new(),
            loop_writes: Vec::new(),
            checks: Vec::new(),
            exits: alloc::vec![ExitSite {
                kind: ExitKind::Variant,
                pc: None,
                known: Vec::new(),
                counts: [0; NCTR],
                why: None,
                written: 0,
            }],
            key_fields,
            why_next: None,
            resumes: Vec::new(),
            deps: core::array::from_fn(|_| core::cell::Cell::new(0)),
            clean: true,
            widths: true,
            forward: false,
            facts: Facts::default(),
            fetch_checked: Vec::new(),
            guest: PhantomData,
        };
        for i in 0..NCTR {
            b.ctr[i] = b.var();
            b.prologue.push(Inst::Set(b.ctr[i], Val::C(0)));
        }
        b.budget = b.var();
        b.prologue.push(Inst::Load(b.budget, G::BUDGET));
        b
    }

    /// A fresh variable.
    pub fn var(&mut self) -> Var {
        let v = self.nvars;
        self.nvars += 1;
        v
    }

    /// Appends an instruction where code goes now.
    pub fn emit(&mut self, i: Inst) {
        if let Some(top) = self.stack.last_mut() {
            top.push(i);
        }
    }

    // ---- checkpoints ---------------------------------------------------------------------------------------------

    /// A point to roll back to.
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint<N> {
        Checkpoint {
            wlog: self.wlog.len(),
            loops: self.loops,
            loop_marks: self.loop_marks.len(),
            loop_writes: self.loop_writes.len(),
            depth: self.stack.len(),
            len: self.stack.last().map_or(0, Vec::len),
            cache: Box::new(self.cache),
            pend: self.pend,
            checks: self.checks.len(),
            exits: self.exits.len(),
            resumes: self.resumes.len(),
            fetch_checked: self.fetch_checked.len(),
        }
    }

    /// Back to `c`: the code since is dropped and the register cache restored (a field first cached since keeps its
    /// harmless prologue load but is not written back); variables allocated since stay allocated, unused.
    pub fn rollback(&mut self, c: &Checkpoint<N>) {
        self.wlog.truncate(c.wlog);
        self.loops = c.loops;
        self.loop_marks.truncate(c.loop_marks);
        self.loop_writes.truncate(c.loop_writes);
        self.stack.truncate(c.depth);
        if let Some(top) = self.stack.last_mut() {
            top.truncate(c.len);
        }
        self.cache = *c.cache;
        self.pend = c.pend;
        self.checks.truncate(c.checks);
        self.exits.truncate(c.exits);
        self.resumes.truncate(c.resumes);
        self.fetch_checked.truncate(c.fetch_checked);
    }

    /// The body's top-level position of the code now (inside an arm or a loop, the construct's), and whether no arm or
    /// loop is open.
    #[must_use]
    pub fn top_pos(&self) -> (usize, bool) {
        (
            self.stack.first().map_or(0, Vec::len),
            self.stack.len() == 1 && self.loops == 0,
        )
    }

    // ---- values --------------------------------------------------------------------------------------------------

    /// `a op b`, folded when both are constants (and a few identities).
    pub fn bin(&mut self, op: Bin, a: Val, b: Val) -> Val {
        if let (Val::C(x), Val::C(y)) = (a, b) {
            return Val::C(fold_bin(op, x, y));
        }
        match (op, a, b) {
            (Bin::Add | Bin::Sub | Bin::Or | Bin::Xor | Bin::Shl | Bin::ShrU | Bin::ShrS, x, Val::C(0))
            | (Bin::Add | Bin::Or | Bin::Xor, Val::C(0), x)
            | (Bin::And, x, Val::C(-1))
            | (Bin::Mul, x, Val::C(1)) => return x,
            (Bin::And, _, Val::C(0)) | (Bin::And, Val::C(0), _) | (Bin::Mul, _, Val::C(0)) => return Val::C(0),
            _ => {}
        }
        if self.forward {
            match self.facts.bin(op, a, b) {
                Comes::To(v) => return v,
                Comes::And(v, m) => return self.bin(Bin::And, v, Val::C(m)),
                Comes::Un(op, v) => return self.un(op, v),
                Comes::Itself => {}
            }
        }
        let d = self.var();
        self.emit(Inst::Bin(d, op, a, b));
        if self.forward {
            self.facts.define_bin(d, op, a, b);
        }
        Val::V(d)
    }

    /// `op a`, folded on a constant.
    pub fn un(&mut self, op: Un, a: Val) -> Val {
        match a {
            Val::C(x) => Val::C(fold_un(op, x)),
            Val::V(_) => {
                if self.forward {
                    match self.facts.un(op, a) {
                        Comes::To(v) => return v,
                        Comes::Un(op, v) => return self.un(op, v),
                        Comes::And(v, m) => return self.bin(Bin::And, v, Val::C(m)),
                        Comes::Itself => {}
                    }
                }
                let d = self.var();
                self.emit(Inst::Un(d, op, a));
                if self.forward {
                    self.facts.define_un(d, op, a);
                }
                Val::V(d)
            }
        }
    }

    /// `a + b`.
    pub fn add(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Add, a, b)
    }
    /// `a - b`.
    pub fn sub(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Sub, a, b)
    }
    /// `a * b`.
    pub fn mul(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Mul, a, b)
    }
    /// `a & b`.
    pub fn and(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::And, a, b)
    }
    /// `a | b`.
    pub fn or(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Or, a, b)
    }
    /// `a ^ b`.
    pub fn xor(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Xor, a, b)
    }
    /// `a << n`.
    pub fn shl(&mut self, a: Val, n: i64) -> Val {
        self.bin(Bin::Shl, a, Val::C(n))
    }
    /// `a >> n`, logical.
    pub fn shru(&mut self, a: Val, n: i64) -> Val {
        self.bin(Bin::ShrU, a, Val::C(n))
    }
    /// `a >> n`, arithmetic.
    pub fn shrs(&mut self, a: Val, n: i64) -> Val {
        self.bin(Bin::ShrS, a, Val::C(n))
    }
    /// `a == b` (0/1).
    pub fn eq(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Eq, a, b)
    }
    /// `a != b` (0/1).
    pub fn ne(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Ne, a, b)
    }
    /// `a < b` signed (0/1).
    pub fn lts(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::LtS, a, b)
    }
    /// `a < b` unsigned (0/1).
    pub fn ltu(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::LtU, a, b)
    }
    /// `a >= b` signed (0/1).
    pub fn ge_s(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::GeS, a, b)
    }
    /// `a >= b` unsigned (0/1).
    pub fn geu(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::GeU, a, b)
    }
    /// `a > b` signed (0/1).
    pub fn gts(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::GtS, a, b)
    }
    /// `a <= b` signed (0/1).
    pub fn les(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::LeS, a, b)
    }
    /// `a` sign-extended from its low `n` bits.
    pub fn sext(&mut self, a: Val, n: u8) -> Val {
        self.un(Un::Sext(n), a)
    }
    /// `a`'s low `n` bits.
    pub fn zext(&mut self, a: Val, n: u8) -> Val {
        self.un(Un::Zext(n), a)
    }
    /// `a == 0` (0/1).
    pub fn eqz(&mut self, a: Val) -> Val {
        self.un(Un::Eqz, a)
    }
    /// `!a` for a 0/1 value.
    pub fn not1(&mut self, a: Val) -> Val {
        self.xor(a, Val::C(1))
    }

    /// `if c { a } else { b }`.
    pub fn select(&mut self, c: Val, a: Val, b: Val) -> Val {
        match c {
            Val::C(x) => {
                if x != 0 {
                    a
                } else {
                    b
                }
            }
            Val::V(_) if a == b => a,
            Val::V(_) => {
                if self.forward
                    && let Some(first) = self.facts.chosen(c)
                {
                    return if first { a } else { b };
                }
                let d = self.var();
                self.emit(Inst::Select(d, c, a, b));
                if self.forward {
                    self.facts.define_either(d, a, b);
                }
                Val::V(d)
            }
        }
    }

    /// A fresh variable holding `v` (a copy that later writes of `v`'s variable do not change).
    pub fn copy(&mut self, v: Val) -> Val {
        match v {
            Val::C(_) => v,
            // written once: no later write changes it
            Val::V(_) if self.facts.once(v) => v,
            Val::V(_) => {
                let d = self.var();
                self.emit(Inst::Set(d, v));
                if self.forward {
                    self.facts.define_either(d, v, v);
                }
                Val::V(d)
            }
        }
    }

    // ---- the register cache ------------------------------------------------------------------------------------

    fn cached(&mut self, f: Field) -> Cached {
        if let Some(c) = self.cache[f.index()] {
            return c;
        }
        let var = self.var();
        self.prologue.push(Inst::Load(var, f));
        if self.forward {
            self.facts.field(var, G::bits(f));
        }
        let c = Cached {
            var,
            dirty: false,
            known: None,
            held: None,
        };
        self.cache[f.index()] = Some(c);
        c
    }

    /// The field's value (a known one consulted whole, [`Builder::deps`]).
    pub fn ld(&mut self, f: Field) -> Val {
        self.ld_bits(f, u64::MAX)
    }

    /// The field's value, of which the caller uses only bits `mask` (a mode bit of a status register): only those
    /// count as consulted ([`Builder::deps`]).
    pub fn ld_bits(&mut self, f: Field, mask: u64) -> Val {
        let c = self.cached(f);
        match c.known {
            Some(k) => {
                self.consult(f, mask);
                Val::C(k)
            }
            None => Val::V(c.held.unwrap_or(c.var)),
        }
    }

    /// Writes the field (the value must already fit its width).
    ///
    /// # Panics
    /// On a field no block may write (the stack configuration): a translator's bug.
    pub fn st(&mut self, f: Field, v: Val) {
        assert!(G::info(f).writable, "a block never writes {}", G::info(f).name);
        let mut c = self.cached(f);
        // the value it holds already
        if v == Val::V(c.var) || c.held.is_some_and(|h| v == Val::V(h)) {
            return;
        }
        self.emit(Inst::Set(c.var, v));
        self.wlog.push(f);
        c.dirty = true;
        c.held = match v {
            Val::V(x) if self.facts.once(v) => Some(x),
            _ => None,
        };
        if self.forward {
            self.facts.stored(c.var, v, G::bits(f));
        }
        c.known = match v {
            Val::C(k) => Some(k),
            Val::V(_) => None,
        };
        self.cache[f.index()] = Some(c);
    }

    /// The field's value known at translation time, if any (consulted whole, [`Builder::deps`]).
    #[must_use]
    pub fn known(&self, f: Field) -> Option<i64> {
        self.known_bits(f, u64::MAX)
    }

    /// [`Builder::known`], of which the caller uses the bits `mask` alone.
    #[must_use]
    pub fn known_bits(&self, f: Field, mask: u64) -> Option<i64> {
        let k = self.peek(f);
        if k.is_some() {
            self.consult(f, mask);
        }
        k
    }

    /// The field's known value, not counted as consulted (for an exit's or a resume point's record).
    fn peek(&self, f: Field) -> Option<i64> {
        self.cache[f.index()].and_then(|c| c.known)
    }

    /// Notes that the translation consulted bits `mask` of field `f`'s known value.
    fn consult(&self, f: Field, mask: u64) {
        if let Some(d) = self.deps.get(f.index()) {
            d.set(d.get() | mask);
        }
    }

    /// Notes that the translation took bits `mask` of `f`'s entry value as known other than through [`Builder::ld`] or
    /// [`Builder::known`] (the front end's copy of the key).
    pub fn depend(&self, f: Field, mask: u64) {
        self.consult(f, mask);
    }

    /// What the block depends on: each field's bits whose known value the translation consulted (read, folded or
    /// decided on) in any code it made, rolled back or not. The dispatcher's key masks come from this
    /// (`front::Key::mask_from`): key bits never consulted may hold any value.
    #[must_use]
    pub fn deps(&self) -> [u64; N] {
        core::array::from_fn(|i| self.deps[i].get())
    }

    /// Whether the block has written the field so far.
    #[must_use]
    pub fn is_dirty(&self, f: Field) -> bool {
        self.cache[f.index()].is_some_and(|c| c.dirty)
    }

    /// Declares the field's value at entry known (the dispatcher entered the block only under it).
    pub fn assume(&mut self, f: Field, v: i64) {
        let c = match self.cache[f.index()] {
            Some(c) => Cached { known: Some(v), ..c },
            None => {
                // not loaded yet: loaded at entry anyway (a block entered at a resume point finds the field as the
                // bundles before it left it); its uses folded
                let var = self.var();
                self.prologue.push(Inst::Load(var, f));
                if self.forward {
                    self.facts.field(var, G::bits(f));
                }
                Cached {
                    var,
                    dirty: false,
                    known: Some(v),
                    held: None,
                }
            }
        };
        self.cache[f.index()] = Some(c);
    }

    /// Field `f` taken as `v` from here on, checked at entry (site 0: not this variant, the state untouched). Only
    /// while the block has not written it and no open loop's body writes it (a later iteration would see the write);
    /// otherwise `false`, nothing assumed.
    pub fn check_at_entry(&mut self, f: Field, v: i64) -> bool {
        if self.is_dirty(f) || self.loop_writes.iter().any(|w| w.contains(&f)) {
            return false;
        }
        if !self.checks.iter().any(|(g, _)| *g == f) {
            self.checks.push((f, v));
        }
        let mut c = self.cached(f);
        c.known = Some(v);
        self.cache[f.index()] = Some(c);
        true
    }

    /// Forgets the known values of `fs`.
    pub fn forget_fields(&mut self, fs: &[Field]) {
        for f in fs {
            if let Some(c) = &mut self.cache[f.index()] {
                c.known = None;
                c.held = None;
            }
        }
    }

    /// Forgets every field's known value (at a resume point).
    pub fn forget_all(&mut self) {
        for c in self.cache.iter_mut().flatten() {
            c.known = None;
            c.held = None;
        }
    }

    /// Every field is read as its own variable from here on, whatever it was written with ([`Builder::forward`]): before
    /// a loop's dry run, which must not decide by a value an iteration changes.
    pub fn let_go(&mut self) {
        for c in self.cache.iter_mut().flatten() {
            c.held = None;
        }
    }

    /// The fields written since `mark` (an index into the write log) are read as their own variables again: what they
    /// were written with is another path's.
    fn let_go_since(&mut self, mark: usize) {
        for f in self.wlog.get(mark..).unwrap_or_default() {
            if let Some(c) = &mut self.cache[f.index()] {
                c.held = None;
            }
        }
    }

    /// Forgets the fields written since `mark` (an index into the write log).
    fn forget_since(&mut self, mark: usize) {
        let fs: Vec<Field> = self.wlog.get(mark..).map(<[Field]>::to_vec).unwrap_or_default();
        self.forget_fields(&fs);
    }

    /// The known values, to restore after a construct that does not change them ([`Builder::restore_known`]).
    #[must_use]
    pub fn known_set(&self) -> [Option<i64>; N] {
        let mut k = [None; N];
        for (i, c) in self.cache.iter().enumerate() {
            k[i] = c.and_then(|c| c.known);
        }
        k
    }

    /// Restores the known values `k` ([`Builder::known_set`]).
    pub fn restore_known(&mut self, k: &[Option<i64>; N]) {
        for (i, c) in self.cache.iter_mut().enumerate() {
            if let Some(c) = c {
                c.known = k[i];
            }
        }
    }

    /// Notes that variable `d` is written once, by the instruction just emitted, with a value of `bits` bits.
    pub fn bits_of(&mut self, d: Var, bits: u8) {
        if self.forward {
            self.facts.bits(d, bits);
        }
    }

    // ---- memory and ports ----------------------------------------------------------------------------------------

    /// The memory's unit at `addr` as `acc` reads it (the fast path, [`Inst::Read`]).
    pub fn read(&mut self, addr: Val, acc: Acc) -> Val {
        let d = self.var();
        self.emit(Inst::Read(d, addr, acc));
        self.bits_of(d, acc.w.bits());
        Val::V(d)
    }

    /// Writes `v`'s low bits at `addr` as `acc` writes them (the fast path, [`Inst::Write`]).
    pub fn write(&mut self, addr: Val, v: Val, acc: Acc) {
        self.emit(Inst::Write(addr, v, acc));
    }

    /// Whether the instruction cache's block `block` holds tag `tag` with `lines` valid (0/1, [`Inst::Fetched`]).
    pub fn fetched(&mut self, block: u8, tag: u16, lines: u8) -> Val {
        let dst = self.var();
        self.emit(Inst::Fetched { dst, block, tag, lines });
        self.bits_of(dst, 1);
        Val::V(dst)
    }

    /// Whether word `index` of the guest's mirror is `word` (0/1).
    pub fn mirrored(&mut self, index: Val, word: Val) -> Val {
        let dst = self.var();
        self.emit(Inst::Mirrored { dst, index, word });
        self.bits_of(dst, 1);
        Val::V(dst)
    }

    /// What the guest's model answers to `what` with `a` and `b` ([`Inst::Ask`]).
    pub fn ask(&mut self, what: u32, a: Val, b: Val) -> Val {
        let dst = self.var();
        self.emit(Inst::Ask { dst, a, b, what });
        Val::V(dst)
    }

    /// The attributes at `index` of the guest's attribute table ([`Inst::Attr`]).
    pub fn attr(&mut self, index: Val) -> Val {
        let d = self.var();
        self.emit(Inst::Attr(d, index));
        self.bits_of(d, 8);
        Val::V(d)
    }

    // ---- control -------------------------------------------------------------------------------------------------

    /// `if c { then } else { otherwise }`; the fields either arm wrote are forgotten after it.
    pub fn if_(&mut self, c: Val, then: impl FnOnce(&mut Self), otherwise: impl FnOnce(&mut Self)) {
        match c {
            Val::C(x) if x != 0 => then(self),
            Val::C(_) => otherwise(self),
            Val::V(_) => {
                let before = self.known_set();
                let pend = self.pend;
                let mark = self.wlog.len();
                self.stack.push(Vec::new());
                then(self);
                let t = self.stack.pop().unwrap_or_default();
                self.restore_known(&before);
                self.let_go_since(mark);
                self.pend = pend;
                self.stack.push(Vec::new());
                otherwise(self);
                let e = self.stack.pop().unwrap_or_default();
                self.restore_known(&before);
                self.pend = pend;
                self.emit(Inst::If(c, t, e));
                self.forget_since(mark);
            }
        }
    }

    /// Opens a loop whose body writes `writes` (from its dry run), materialising the counters first; the caller has
    /// already forgotten those fields.
    pub fn loop_begin(&mut self, writes: Vec<Field>) {
        self.materialize();
        self.stack.push(Vec::new());
        self.loops += 1;
        self.loop_marks.push(self.wlog.len());
        self.loop_writes.push(writes);
    }

    /// Closes the innermost loop: the fields its body wrote are forgotten after it.
    pub fn loop_end(&mut self) {
        self.materialize();
        self.loops = self.loops.saturating_sub(1);
        let body = self.stack.pop().unwrap_or_default();
        self.emit(Inst::Loop(body));
        self.loop_writes.pop();
        let mark = self.loop_marks.pop().unwrap_or(0);
        self.forget_since(mark);
    }

    /// Adds `n` to counter `i` (straight-line: known at translation time).
    pub fn count(&mut self, i: usize, n: i64) {
        self.pend[i] += n;
    }

    /// Adds `v` to counter `i`: a constant to its straight-line part, a value (a condition's 0 or 1) to its variable
    /// where the code stands.
    pub fn count_val(&mut self, i: usize, v: Val) {
        match v {
            Val::C(n) => self.pend[i] += n,
            Val::V(_) => {
                let c = self.ctr[i];
                self.emit(Inst::Bin(c, Bin::Add, Val::V(c), v));
            }
        }
    }

    /// The counters' pending parts written into their variables.
    pub fn materialize(&mut self) {
        for i in 0..NCTR {
            if self.pend[i] != 0 {
                let v = self.ctr[i];
                self.emit(Inst::Bin(v, Bin::Add, Val::V(v), Val::C(self.pend[i])));
                self.pend[i] = 0;
            }
        }
    }

    /// The bundles run so far (a value).
    pub fn steps_now(&mut self) -> Val {
        let v = Val::V(self.ctr[STEPS]);
        self.add(v, Val::C(self.pend[STEPS]))
    }

    /// The instructions run so far (a value).
    pub fn instr_now(&mut self) -> Val {
        let v = Val::V(self.ctr[INSTR]);
        self.add(v, Val::C(self.pend[INSTR]))
    }

    /// The cycles run so far (a value).
    pub fn cycles_now(&mut self) -> Val {
        let v = Val::V(self.ctr[CYCLES]);
        self.add(v, Val::C(self.pend[CYCLES]))
    }

    /// A side exit's site reached other than by an [`Inst::Exit`] (a memory miss, [`Acc::miss`]), at instruction `pc`:
    /// recorded as [`Builder::exit_with`] records one, with no instruction emitted. The front end makes it before the
    /// instruction writes anything (the commit rule), so the exit is precise.
    pub fn side_site(&mut self, pc: u32) -> u16 {
        let site = u16::try_from(self.exits.len()).unwrap_or(u16::MAX);
        let key = self.key_fields.iter().map(|f| self.peek(*f)).collect();
        let written = self
            .key_fields
            .iter()
            .enumerate()
            .filter(|(_, f)| self.is_dirty(**f))
            .fold(0u32, |w, (i, _)| w | 1 << i);
        self.exits.push(ExitSite {
            kind: ExitKind::Side,
            pc: Some(pc),
            known: key,
            counts: self.pend,
            why: self.why_next.take(),
            written,
        });
        site
    }

    /// Leaves the block at a new exit site of kind `kind`, the pc written as `pc`, after `before` (the exit path's own
    /// writes); the site's index.
    pub fn exit_with(&mut self, kind: ExitKind, pc: Val, before: impl FnOnce(&mut Self)) -> u16 {
        let known = self.known_set();
        let pend = self.pend;
        let mark = self.wlog.len();
        before(self);
        // a constant pc and the counters' straight-line part are the site's, applied by the dispatcher: no code
        let static_pc = match pc {
            Val::C(p) => u32::try_from(p).ok(),
            Val::V(_) => None,
        };
        if static_pc.is_none() {
            self.st(G::PC, pc);
        }
        let counts = self.pend;
        let site = u16::try_from(self.exits.len()).unwrap_or(u16::MAX);
        let key = self.key_fields.iter().map(|f| self.peek(*f)).collect();
        let written = self
            .key_fields
            .iter()
            .enumerate()
            .filter(|(_, f)| self.is_dirty(**f))
            .fold(0u32, |w, (i, _)| w | 1 << i);
        self.exits.push(ExitSite {
            kind,
            pc: static_pc,
            known: key,
            counts,
            why: self.why_next.take(),
            written,
        });
        self.emit(Inst::Exit(site));
        self.restore_known(&known);
        self.let_go_since(mark);
        self.pend = pend;
        site
    }

    /// A guard: unless `ok`, leave at the bundle at `pc` (a side exit) with the state as the bundle found it.
    ///
    /// # Errors
    /// A guard that always fails: the bundle is untranslatable.
    #[track_caller]
    pub fn guard(&mut self, ok: Val, pc: i64) -> Result<(), Untranslatable> {
        let at = core::panic::Location::caller();
        self.guard_at(ok, pc, at)
    }

    /// [`Builder::guard`] made at `at` (its side exit's [`ExitSite::why`]).
    ///
    /// # Errors
    /// A guard that always fails: the bundle is untranslatable.
    pub fn guard_at(
        &mut self,
        ok: Val,
        pc: i64,
        at: &'static core::panic::Location<'static>,
    ) -> Result<(), Untranslatable> {
        match ok {
            Val::C(x) if x != 0 => Ok(()),
            Val::C(_) => Err(Untranslatable("a guard that always fails")),
            Val::V(_) => {
                let bad = self.eqz(ok);
                self.if_(
                    bad,
                    |b| {
                        b.why_next = Some(at);
                        b.exit_with(ExitKind::Side, Val::C(pc), |_| {});
                    },
                    |_| {},
                );
                Ok(())
            }
        }
    }

    /// A guard given as its failure: leave at the bundle at `pc` (a side exit) where `bad` is not 0 (a bundle's guards
    /// or-ed, `front::Tx::guards_or`).
    ///
    /// # Errors
    /// A guard that always fails: the bundle is untranslatable.
    #[track_caller]
    pub fn guard_bad(&mut self, bad: Val, pc: i64) -> Result<(), Untranslatable> {
        match bad {
            Val::C(0) => Ok(()),
            Val::C(_) => Err(Untranslatable("a guard that always fails")),
            Val::V(_) => {
                let at = core::panic::Location::caller();
                self.if_(
                    bad,
                    |b| {
                        b.why_next = Some(at);
                        b.exit_with(ExitKind::Side, Val::C(pc), |_| {});
                    },
                    |_| {},
                );
                Ok(())
            }
        }
    }

    /// The instruction defining `v` in the list being built (the bundle's own code), if there.
    #[must_use]
    pub fn def_here(&self, v: Var) -> Option<Inst> {
        self.stack.last()?.iter().rev().find(|x| defines(x, v)).cloned()
    }

    /// [`Builder::def_here`] of a value (a constant has none).
    #[must_use]
    pub fn def_here_of(&self, v: &Val) -> Option<Inst> {
        match *v {
            Val::V(x) => self.def_here(x),
            Val::C(_) => None,
        }
    }

    // ---- resume points ------------------------------------------------------------------------

    /// Marks the current position as a resume point ([`crate::ir::Func::resumes`]), only at the body's top level (no
    /// arm or loop open): its index among the marks, or `None`.
    pub fn resume_point(&mut self) -> Option<usize> {
        if self.stack.len() != 1 || self.loops != 0 {
            return None;
        }
        let at = self.stack.first().map_or(0, Vec::len);
        // a run begun here has no variable of the body's
        self.let_go();
        let mut dirty = [false; N];
        for (d, c) in dirty.iter_mut().zip(self.cache.iter()) {
            *d = c.is_some_and(|c| c.dirty);
        }
        self.resumes.push(ResumeMark {
            at,
            counts: self.pend,
            known: self.known_set(),
            dirty,
            fetched: Vec::new(),
        });
        Some(self.resumes.len() - 1)
    }

    // ---- the result ----------------------------------------------------------------------------------------------

    /// The function, its exit sites, its entry checks and its resume points: the body as built (the budget checks'
    /// placeholders, [`BUDGET_MARK`] + `i`, replaced by `marks[i]`) after the entry checks (site 0), and an epilogue
    /// writing back every field the block wrote and the counters. Only the resume points that no earlier body value is
    /// used past are kept, each with its index among the marks, in [`Func::resumes`]' order.
    #[must_use]
    pub fn finish(mut self, marks: &[i64]) -> Finished<N> {
        let mut body = self.stack.swap_remove(0);
        patch_mark(&mut body, marks);
        let mut checks = self.checks.clone();
        checks.sort_unstable();
        let mut pre_len = 0;
        if !self.checks.is_empty() {
            // the entry checks, ahead of the body: the cached variables hold the entry's values there
            let mut pre = Vec::new();
            let mut all = Val::C(1);
            for (f, v) in core::mem::take(&mut self.checks) {
                let Some(c) = self.cache[f.index()] else { continue };
                let d = self.var();
                pre.push(Inst::Bin(d, Bin::Eq, Val::V(c.var), Val::C(v)));
                let e = self.var();
                pre.push(Inst::Bin(e, Bin::And, all, Val::V(d)));
                all = Val::V(e);
            }
            let bad = self.var();
            pre.push(Inst::Un(bad, Un::Eqz, all));
            // nothing has run: the cached variables still hold the entry's values, so the write-back stores them
            pre.push(Inst::If(Val::V(bad), alloc::vec![Inst::Exit(0)], Vec::new()));
            pre_len = pre.len();
            pre.append(&mut body);
            body = pre;
        }
        let mut epilogue = Vec::new();
        for (i, c) in self.cache.iter().enumerate() {
            if let Some(c) = c
                && c.dirty
            {
                epilogue.push(Inst::Store(Field::new(i as u8), Val::V(c.var)));
            }
        }
        for i in 0..NCTR {
            epilogue.push(Inst::Store(G::COUNTERS[i], Val::V(self.ctr[i])));
        }
        // the code cleaned up, the resume points' positions moved with it
        let n = body.len();
        let map: Vec<usize> = if self.clean {
            let marks: Vec<usize> = self.resumes.iter().map(|m| m.at + pre_len).collect();
            crate::opt::clean(
                &mut self.prologue,
                &mut body,
                &mut epilogue,
                self.nvars,
                &marks,
                // the dead definitions by liveness too (`crate::live`)
                crate::opt::Tidy {
                    widths: self.widths,
                    dse: true,
                },
                G::FIELDS,
            )
        } else {
            (0..=n).collect()
        };
        // the resume points no body value crosses (a variable defined in the body before one and used after it)
        let crossed = crossed_points(&self.prologue, &body, self.nvars);
        let mut resumes = Vec::new();
        let mut kept = Vec::new();
        let checked = core::mem::take(&mut self.fetch_checked);
        for (k, mut m) in core::mem::take(&mut self.resumes).into_iter().enumerate() {
            // the cache's blocks a check before the point holds for code after it (the dispatcher's to check there)
            m.fetched = checked
                .iter()
                .filter(|e| e.3 < m.at && e.4 >= m.at)
                .map(|e| (e.0, e.1, e.2))
                .collect();
            let at = map.get(m.at + pre_len).copied().unwrap_or(usize::MAX);
            if at == 0 || at >= body.len() || crossed.get(at).copied().unwrap_or(true) {
                continue;
            }
            if resumes.last().is_some_and(|&r| r as usize >= at) {
                continue;
            }
            resumes.push(at as u32);
            kept.push((k, m));
        }
        Finished {
            func: Func {
                nvars: self.nvars,
                prologue: self.prologue,
                body,
                epilogue,
                resumes,
                chains: Vec::new(),
                unit: STEPS as u8,
                left: 0,
            },
            exits: self.exits,
            checks,
            resumes: kept,
        }
    }
}

/// What [`Builder::finish`] makes.
#[derive(Clone, Debug)]
pub struct Finished<const N: usize> {
    /// The function.
    pub func: Func,
    /// Its exit sites.
    pub exits: Vec<ExitSite>,
    /// Its entry checks.
    pub checks: Vec<(Field, i64)>,
    /// Its resume points kept, each with its index among the marks, in [`Func::resumes`]' order.
    pub resumes: Vec<(usize, ResumeMark<N>)>,
}

/// For each index `i` of `body`'s top-level instructions: whether a variable the body defines before `i` (the
/// prologue's aside) is used at or after `i` — a run begun at `i` would read it undefined.
fn crossed_points(prologue: &[Inst], body: &[Inst], nvars: u32) -> Vec<bool> {
    let n = nvars as usize;
    let mut pro = alloc::vec![false; n];
    for x in prologue {
        x.for_each_def_deep(|v| {
            if let Some(p) = pro.get_mut(v as usize) {
                *p = true;
            }
        });
    }
    let (mut first_def, mut last_use) = (alloc::vec![usize::MAX; n], alloc::vec![0usize; n]);
    let mut used = alloc::vec![false; n];
    for (i, x) in body.iter().enumerate() {
        x.for_each_def_deep(|v| {
            if let Some(d) = first_def.get_mut(v as usize)
                && *d == usize::MAX
            {
                *d = i;
            }
        });
        x.for_each_use_deep(|v| {
            if let (Some(u), Some(s)) = (last_use.get_mut(v as usize), used.get_mut(v as usize)) {
                *u = i;
                *s = true;
            }
        });
    }
    let mut crossed = alloc::vec![false; body.len() + 1];
    for v in 0..n {
        if pro[v] || !used[v] || first_def[v] == usize::MAX {
            continue;
        }
        for c in crossed.iter_mut().take(last_use[v] + 1).skip(first_def[v] + 1) {
            *c = true;
        }
    }
    crossed
}

/// Whether `x` (its arms and body too) defines `v`.
fn defines(x: &Inst, v: Var) -> bool {
    let mut found = false;
    x.for_each_def_deep(|d| found |= d == v);
    found
}

/// The placeholders of a block's budget checks, `BUDGET_MARK + i` for its `i`-th: the bundles it may run before its
/// next check, known only when the block is done ([`Builder::finish`]).
pub const BUDGET_MARK: i64 = 0x7FF0_0000_0000_0000;

fn patch_mark(xs: &mut [Inst], marks: &[i64]) {
    let fix = |v: &mut Val| {
        if let Val::C(c) = *v
            && c >= BUDGET_MARK
            && let Some(&n) = usize::try_from(c - BUDGET_MARK).ok().and_then(|i| marks.get(i))
        {
            *v = Val::C(n);
        }
    };
    for x in xs {
        match x {
            Inst::Bin(_, _, a, b) => {
                fix(a);
                fix(b);
            }
            Inst::If(_, t, e) => {
                patch_mark(t, marks);
                patch_mark(e, marks);
            }
            Inst::Loop(b) => patch_mark(b, marks),
            _ => {}
        }
    }
}
