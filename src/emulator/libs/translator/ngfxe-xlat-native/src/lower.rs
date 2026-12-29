// SPDX-License-Identifier: MPL-2.0

//! **The lowering**: a block's IR ([`Func`]) as one Cranelift function `(regs, mem, frame, cb) -> i64` (the guest's
//! register file, the run's memory, the [`Frame`], the run's context for the trampolines), returning the block's exit
//! site. Generic over the guest ([`Guest`]): its fields' offsets and widths, its memory ([`Mem`]), its tables in the
//! frame.
//!
//! - **Values** are `i64`. An IR variable defined once, outside any branch or loop, is an SSA value; every other one is
//!   a Cranelift variable.
//! - **Control**: an `If` two blocks and a join, a `Loop` a header block and an exit block, an `Exit` the exit variable
//!   set and a jump to the epilogue (the write-back, the counters), which returns it.
//! - **What a block touches** (the safety argument for the call in `crate::jit`): a [`Field`] at its offset from the
//!   register file or the frame (each inside its base, [`Guest::FIELDS`]: the guest's field table's test); the run's
//!   memory through the guest's [`Mem`], a window's unit at `mem + ((a & mask) << shift)` inside the [`Mem::bytes`] the
//!   run requires ([`Mem::fits`], checked here for each access; the C55x's `mem + 2·(w & 0xFFFF)`), or a TLB's entry
//!   inside the register file and its unit at `mem + ((va + addend) & (bytes − 1) & !(width − 1))`; the attribute
//!   table's bytes at `frame + attr + (p & (len − 1))` ([`Guest::ATTR`]: the C55x's granules, `& 0x7FF`); the fetch
//!   mirror's words at `frame + mirror + 4·b`, `b` a static block index under [`Guest::MIRROR`]'s length; with the
//!   feature `copr`, the coprocessor's second result, read at its word in the guest part (the guest's `COPR` table);
//!   the trampolines, called with `cb`. No other address is formed, whatever the IR holds. An address's mask is left out
//!   only where the instruction that made the value bounds it already (a 16-bit load, a mask, a constant, a right shift
//!   of such: `Lower::fits`).
//! - **Chain points** ([`Imports::chain`]): an exit at one leaves as any exit does, its value [`chain_exit`]'s — the
//!   site and the point — for the executor's run to follow the point's link.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{self, Block, FuncRef, InstBuilder, MemFlagsData, Value, types};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};

use ngfxe_xlat::exec::abi::{CODE_BITS, CODE_MASK, chain_exit, fill_end};
use ngfxe_xlat::field::{Field, W};
use ngfxe_xlat::frame::{Frame, Head, part_offset};
use ngfxe_xlat::guest::Guest;
use ngfxe_xlat::ir::{Acc, Bin, Func, Inst, Order, Un, Val};
use ngfxe_xlat::mem::{Mem, TLB_ADDEND, TLB_ENTRY, TLB_READ, TLB_WRITE};

/// The trampolines a block calls, declared in its function.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Imports {
    /// `port_read(cb, port, at) -> word << 2 | code` ([`ngfxe_xlat::exec::abi::pack`]).
    pub(crate) read: FuncRef,
    /// `port_write(cb, port, value, at) -> code`.
    pub(crate) write: FuncRef,
    /// `far_read(cb, word, at) -> word << 2 | code`.
    pub(crate) far: FuncRef,
    /// `far_read2(cb, word, at) -> long << 2 | code`: two units in one access (`Inst::FarRead2`); declared only in a
    /// block that holds one.
    pub(crate) far2: Option<FuncRef>,
    /// `waits(cb, frame) -> cycles or -1`: a bundle's waits taken in the block (`Inst::Waits`, the guest's
    /// `Guest::waits`); declared only in a block that holds one.
    pub(crate) waits: Option<FuncRef>,
    /// `far_write(cb, frame, word, value, at) -> code`: a write outside the fast path (`Inst::FarWrite`, the guest's
    /// `Guest::far_write` over the frame and the run's ports); declared only in a block that holds one.
    pub(crate) far_write: Option<FuncRef>,
    /// `ask(cb, frame, a, b, what) -> answer`: a question to the guest's model (`Inst::Ask`, the guest's `Guest::ask`
    /// over the frame and the run's ports); declared only in a block that holds one.
    pub(crate) ask: Option<FuncRef>,
    /// `log_write(cb, word)`: a data word written ([`crate::NativeOptions::log_writes`]).
    pub(crate) log: FuncRef,
    /// `fill(cb, frame, lo, hi | frozen << 31) -> cycles or -1` ([`fill_end`]): a bundle's own fetch, its misses filled
    /// (`Inst::Fill`: the guest's `Guest::fill` over the frame and the run's ports).
    pub(crate) fill: FuncRef,
    /// `cross(cb, frame, now, cycles) -> 0|1`: the machine's step crossed inside the block (`Inst::Cross`:
    /// `ngfxe_xlat::exec::cross_in` over the frame and the run's ports), past the frame's edge.
    pub(crate) cross: FuncRef,
    /// `copr(cb, frame, op, a, b, c) -> first << 2 | code`: a coprocessor's operation (`Inst::Copr`, the guest's
    /// `Guest::copr`), its second result left in the frame at the guest's table; declared only in a block that holds
    /// one.
    #[cfg(feature = "copr")]
    pub(crate) copr: Option<FuncRef>,
    /// The chain points' exits marked ([`chain_exit`]): the executor follows links.
    pub(crate) chain: bool,
}

/// The attribute table's offset in the frame ([`Guest::ATTR`]).
const fn attr_at<G: Guest>() -> i32 {
    (part_offset::<G::Part>() + G::ATTR.offset) as i32
}
/// The step's edge's offset in the frame (`Inst::Cross`).
const EDGE: i32 = core::mem::offset_of!(Head, edge) as i32;
/// The fetch mirror's words' offset in the frame ([`Guest::MIRROR`]).
const fn mirror_at<G: Guest>() -> i32 {
    (part_offset::<G::Part>() + G::MIRROR.offset) as i32
}
/// The entry's offset in the frame (0 the block's start, `n` its `n`-th resume point).
const ENTRY: i32 = core::mem::offset_of!(Head, entry) as i32;
/// The coprocessor's second result's offset in the frame (`Guest::COPR`).
#[cfg(feature = "copr")]
const fn copr_at<G: Guest>() -> i32 {
    (part_offset::<G::Part>() + G::COPR.offset) as i32
}

/// Builds `f`'s code into `func` (signature `(i64, i64, i64, i64) -> i64`) with the trampolines `imports`, as `opts`
/// asks; `fc` is the target's frontend configuration.
///
/// # Panics
/// On a guest whose frame or register file a field, a table or the TLB does not lie inside (a guest's bug, checked
/// before any code is made).
pub(crate) fn build<G: Guest>(
    func: &mut ir::Function,
    fctx: &mut FunctionBuilderContext,
    f: &Func,
    imports: Imports,
    opts: crate::NativeOptions,
    fc: TargetFrontendConfig,
) {
    layout_holds::<G>();
    let mut b = FunctionBuilder::new(func, fctx);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    b.seal_block(entry);
    let params = b.block_params(entry).to_vec();
    let exit = b.declare_var(types::I64);
    let zero = b.ins().iconst(types::I64, 0);
    b.def_var(exit, zero);
    let epi = b.create_block();
    let mut lw = Lower::<G>::new(
        b,
        f,
        imports,
        opts,
        [params[0], params[1], params[2], params[3]],
        (exit, epi),
    );
    lw.member(f);
    let r = lw.b.use_var(exit);
    lw.b.ins().return_(&[r]);
    lw.b.seal_all_blocks();
    lw.b.finalize(fc);
}

/// The guest's layout checked for the safety argument in this module's head: every field inside its base, the tables
/// inside the frame, the TLB inside the register file — constants, so a guest's bug fails the first compile, never a
/// run.
fn layout_holds<G: Guest>() {
    let frame = size_of::<Frame<G::Part>>();
    for i in G::FIELDS {
        let base = if i.frame { frame } else { size_of::<G::Regs>() };
        assert!(
            i.offset + i.w.bytes() as usize <= base,
            "the field {} outside its base",
            i.name
        );
    }
    assert!(
        G::ATTR.len == 0 || G::ATTR.len.is_power_of_two(),
        "the attribute table's length a power of two"
    );
    assert!(
        part_offset::<G::Part>() + G::ATTR.offset + G::ATTR.len <= frame,
        "the attributes outside the frame"
    );
    assert!(
        part_offset::<G::Part>() + G::MIRROR.offset + 4 * G::MIRROR.len <= frame,
        "the mirror outside the frame"
    );
    #[cfg(feature = "copr")]
    assert!(
        part_offset::<G::Part>() + G::COPR.offset + 8 * G::COPR.len <= frame,
        "the coprocessor's result outside the frame"
    );
    if let Mem::Tlb { offset, bits, .. } = G::MEM {
        assert!(
            offset as usize + ((TLB_ENTRY as usize) << bits) <= size_of::<G::Regs>(),
            "the soft TLB outside the register file"
        );
    }
}

/// Field `f` loaded from its home, zero-extended from its width.
fn load_home<G: Guest>(b: &mut FunctionBuilder<'_>, regs: Value, frame: Value, f: Field) -> Value {
    let flags = MemFlagsData::trusted();
    let i = G::info(f);
    let base = if i.frame { frame } else { regs };
    let off = i.offset as i32;
    match i.w {
        W::B1 | W::B8 => b.ins().uload8(types::I64, flags, base, off),
        W::B16 => b.ins().uload16(types::I64, flags, base, off),
        W::B32 => b.ins().uload32(flags, base, off),
        W::B64 => b.ins().load(types::I64, flags, base, off),
    }
}

/// Field `f`'s home takes `x`'s low bits (a flag 0 or 1, as the safe executor's `Guest::set` takes any non-zero for 1).
fn store_home<G: Guest>(b: &mut FunctionBuilder<'_>, regs: Value, frame: Value, f: Field, x: Value) {
    let flags = MemFlagsData::trusted();
    let i = G::info(f);
    let base = if i.frame { frame } else { regs };
    let off = i.offset as i32;
    match i.w {
        W::B1 => {
            let c = b.ins().icmp_imm_s(IntCC::NotEqual, x, 0);
            b.ins().store(flags, c, base, off)
        }
        W::B8 => b.ins().istore8(flags, x, base, off),
        W::B16 => b.ins().istore16(flags, x, base, off),
        W::B32 => b.ins().istore32(flags, x, base, off),
        W::B64 => b.ins().store(flags, x, base, off),
    };
}

/// Each variable's home field, when the variable caches a field the block writes back (defined in the prologue, stored
/// by the epilogue): it then lives in the field itself, without the prologue's load and the epilogue's store. Exact
/// because the field holds that value at entry (the dispatcher enters a block only under its key; the frame's counters
/// are zeroed before each run) and nothing else writes it during the block.
fn homes(f: &Func) -> Vec<Option<Field>> {
    let mut home = vec![None; f.nvars as usize];
    let mut prologue = vec![false; f.nvars as usize];
    for i in &f.prologue {
        if let Inst::Load(v, _) | Inst::Set(v, Val::C(_)) = i
            && let Some(p) = prologue.get_mut(*v as usize)
        {
            *p = true;
        }
    }
    for i in &f.epilogue {
        if let Inst::Store(fld, Val::V(v)) = i
            && prologue.get(*v as usize).copied().unwrap_or(false)
            && let Some(h) = home.get_mut(*v as usize)
        {
            *h = Some(*fld);
        }
    }
    home
}

/// How many times each variable is assigned, and whether one assignment is inside a branch or a loop.
fn count_defs(xs: &[Inst], n: &mut [(u32, bool)], nested: bool) {
    for x in xs {
        x.for_each_def(|v| {
            if let Some(e) = n.get_mut(v as usize) {
                e.0 += 1;
                e.1 |= nested;
            }
        });
        for arm in x.arms() {
            count_defs(arm, n, true);
        }
    }
}

struct Lower<'a, G: Guest> {
    b: FunctionBuilder<'a>,
    /// The chain points' exit sites (`Func::chains`), when the code follows links.
    chains: Vec<u16>,
    vars: Vec<Option<Variable>>,
    ssa: Vec<Option<Value>>,
    /// Each variable's home field, when it lives there (`homes`).
    homes: Vec<Option<Field>>,
    /// The prologue is being lowered (a home's definitions there are its entry value).
    prologue: bool,
    regs: Value,
    mem: Value,
    frame: Value,
    cb: Value,
    imports: Imports,
    log: bool,
    /// The open loops: their header and exit blocks.
    loops: Vec<(Block, Block)>,
    epi: Block,
    exit: Variable,
    /// The code since the last terminator is unreachable (a block is opened for it).
    dead: bool,
    guest: core::marker::PhantomData<G>,
}

impl<'a, G: Guest> Lower<'a, G> {
    /// The lowering of `f` into `b`: its variables (an SSA value where defined once outside any branch or loop, else a
    /// Cranelift variable), its homes, its chain points; `pa` the register file, the RAM, the frame and the context,
    /// `out` the exit's variable and the epilogue's block.
    fn new(
        mut b: FunctionBuilder<'a>,
        f: &Func,
        imports: Imports,
        opts: crate::NativeOptions,
        pa: [Value; 4],
        out: (Variable, Block),
    ) -> Lower<'a, G> {
        let (log, fields_in_memory) = (opts.log_writes, opts.fields_in_memory);
        // a variable defined once, outside any branch or loop, is an SSA value; the rest Cranelift variables
        let mut defs = vec![(0u32, false); f.nvars as usize];
        count_defs(&f.prologue, &mut defs, false);
        count_defs(&f.body, &mut defs, false);
        count_defs(&f.epilogue, &mut defs, false);
        // a field the block caches and writes back lives in its home -- the register file or the frame -- not in a
        // variable (`homes`)
        let homes = if fields_in_memory {
            homes(f)
        } else {
            vec![None; f.nvars as usize]
        };
        let vars: Vec<Option<Variable>> = defs
            .iter()
            .zip(&homes)
            .map(|(&(n, nested), h)| (h.is_none() && (n != 1 || nested)).then(|| b.declare_var(types::I64)))
            .collect();
        // the chain points: only where the epilogue writes nothing back (every field in its home: the counters go on
        // from block to block in the frame)
        let chains = if imports.chain
            && f.epilogue.iter().all(
                |i| matches!(i, Inst::Store(fld, Val::V(x)) if homes.get(*x as usize).copied().flatten() == Some(*fld)),
            ) {
            f.chains.clone()
        } else {
            Vec::new()
        };
        Lower {
            chains,
            b,
            vars,
            ssa: vec![None; f.nvars as usize],
            homes,
            prologue: true,
            regs: pa[0],
            mem: pa[1],
            frame: pa[2],
            cb: pa[3],
            imports,
            log,
            loops: Vec::new(),
            epi: out.1,
            exit: out.0,
            dead: false,
            guest: core::marker::PhantomData,
        }
    }

    /// `f`'s code from the current block: its prologue, its body (its resume points chosen by the frame's entry), its
    /// epilogue at the exits' block — left in the epilogue's block, after its code.
    fn member(&mut self, f: &Func) {
        self.insts(&f.prologue);
        self.prologue = false;
        if f.resumes.is_empty() {
            self.insts(&f.body);
        } else {
            self.resumable(&f.body, &f.resumes);
        }
        if !self.dead {
            self.b.ins().jump(self.epi, &[]);
        }
        self.b.switch_to_block(self.epi);
        self.b.seal_block(self.epi);
        self.dead = false;
        self.insts(&f.epilogue);
    }

    /// Whether `v` holds no bit above its low `bits` by how it was made: a narrow load, a mask, a 0/1 widened, a
    /// constant, a right shift of such (an address's mask left out where it is).
    fn fits(&self, v: Value, bits: u8) -> bool {
        self.fits_at(v, bits, 0)
    }

    fn fits_at(&self, v: Value, bits: u8, depth: u8) -> bool {
        use cranelift_codegen::ir::{InstructionData, Opcode, ValueDef};
        if bits >= 64 {
            return true;
        }
        if depth > 4 {
            return false;
        }
        let dfg = &self.b.func.dfg;
        let ValueDef::Result(inst, 0) = dfg.value_def(v) else {
            return false;
        };
        let within = |x: u64| x >> bits == 0;
        match dfg.insts[inst] {
            InstructionData::Load { opcode, .. } => match opcode {
                Opcode::Uload8 => bits >= 8,
                Opcode::Uload16 => bits >= 16,
                Opcode::Uload32 => bits >= 32,
                _ => false,
            },
            // a mask by a constant
            InstructionData::Binary {
                opcode: Opcode::Band,
                args,
            } => args.iter().any(|&a| {
                matches!(dfg.value_def(a), ValueDef::Result(i, 0)
                    if matches!(dfg.insts[i], InstructionData::UnaryImm { opcode: Opcode::Iconst, imm }
                        if within(imm.bits() as u64)))
            }),
            InstructionData::UnaryImm {
                opcode: Opcode::Iconst,
                imm,
            } => within(imm.bits() as u64),
            // a right shift by a constant of a value that fits `bits` plus the shift
            InstructionData::Binary {
                opcode: Opcode::Ushr,
                args: [x, k],
            } => match dfg.value_def(k) {
                ValueDef::Result(i, 0) => match dfg.insts[i] {
                    InstructionData::UnaryImm {
                        opcode: Opcode::Iconst,
                        imm,
                    } if (0..64).contains(&imm.bits()) => {
                        self.fits_at(x, bits.saturating_add(imm.bits() as u8), depth + 1)
                    }
                    _ => false,
                },
                _ => false,
            },
            // a comparison's 0 or 1, widened
            InstructionData::Unary {
                opcode: Opcode::Uextend,
                arg,
            } => matches!(dfg.value_def(arg), ValueDef::Result(i, 0)
                if matches!(dfg.insts[i], InstructionData::IntCompare { .. })),
            _ => false,
        }
    }

    fn val(&mut self, v: Val) -> Value {
        match v {
            Val::C(c) => self.b.ins().iconst(types::I64, c),
            Val::V(x) => {
                if let Some(f) = self.home(x) {
                    return self.load_field(f);
                }
                match self.vars.get(x as usize).copied().flatten() {
                    Some(var) => self.b.use_var(var),
                    // the builder defines every variable before its uses: an undefined one reads 0
                    None => match self.ssa.get(x as usize).copied().flatten() {
                        Some(s) => s,
                        None => self.b.ins().iconst(types::I64, 0),
                    },
                }
            }
        }
    }

    fn def(&mut self, x: u32, v: Value) {
        if let Some(f) = self.home(x) {
            // the prologue's definitions of a home are its value at entry, which the field holds already
            if !self.prologue {
                self.store_field(f, v);
            }
            return;
        }
        match self.vars.get(x as usize).copied().flatten() {
            Some(var) => self.b.def_var(var, v),
            None => {
                if let Some(s) = self.ssa.get_mut(x as usize) {
                    *s = Some(v);
                }
            }
        }
    }

    /// The variable's home field, when it lives there.
    fn home(&self, x: u32) -> Option<Field> {
        self.homes.get(x as usize).copied().flatten()
    }

    /// Field `f`, zero-extended from its width.
    fn load_field(&mut self, f: Field) -> Value {
        let frame = if G::info(f).frame { self.frame } else { self.regs };
        load_home::<G>(&mut self.b, self.regs, frame, f)
    }

    /// Field `f` takes `x`'s low bits (a flag 0 or 1, as the safe executor's `field::set` takes any non-zero for 1).
    fn store_field(&mut self, f: Field, x: Value) {
        let frame = if G::info(f).frame { self.frame } else { self.regs };
        store_home::<G>(&mut self.b, self.regs, frame, f, x);
    }

    /// The address of the memory's unit at `a` for an access of `acc` ([`ngfxe_xlat::mem::Mem`]): a window's `mem +
    /// ((a & mask) << shift)` — the C55x's `mem + 2·(a & 0xFFFF)`; a TLB's from its entry, the access leaving at its
    /// miss's exit where the entry does not map its page for it (`write`: the write tag).
    ///
    /// # Panics
    /// On an access the guest's layout does not fit ([`Mem::fits`]): a guest's bug, never a run's.
    fn unit_addr(&mut self, a: Val, acc: Acc, write: bool) -> Value {
        assert!(G::MEM.fits(acc.bytes()), "an access the memory's layout does not fit");
        if let Mem::Tlb {
            offset,
            bits,
            page,
            bytes,
        } = G::MEM
            && acc.miss != 0
        {
            return self.tlb_addr(a, acc, write, (offset, bits, page, bytes));
        }
        let (mask, shift) = G::MEM.own(acc.bytes());
        let a = self.val(a);
        // the mask where the value's own instruction does not bound it already (one that aligns too always stands)
        let bits = (64 - mask.leading_zeros()) as u8;
        let w = if mask.trailing_ones() == u32::from(bits) && self.fits(a, bits) {
            a
        } else {
            self.b.ins().band_imm_u(a, mask as i64)
        };
        let o = if shift == 0 {
            w
        } else {
            self.b.ins().ishl_imm_u(w, i64::from(shift))
        };
        self.b.ins().iadd(self.mem, o)
    }

    /// A soft TLB's access ([`Mem::Tlb`]): the entry of `va`'s page read from the register file and its read or
    /// write tag compared with the page's address and the access's misaligned bits (unequal: the miss's exit, out of
    /// line); then the unit's address from the entry's addend, masked to the memory and aligned to the access.
    fn tlb_addr(&mut self, a: Val, acc: Acc, write: bool, (offset, bits, page, bytes): (u32, u8, u8, usize)) -> Value {
        let flags = MemFlagsData::trusted();
        let w = i64::from(acc.bytes());
        let a = self.val(a);
        let va = if self.fits(a, 32) {
            a
        } else {
            self.b.ins().band_imm_u(a, 0xFFFF_FFFF)
        };
        let idx = self.b.ins().ushr_imm_u(va, i64::from(page));
        let idx = self.b.ins().band_imm_u(idx, (1i64 << bits) - 1);
        let off = self.b.ins().imul_imm_u(idx, i64::from(TLB_ENTRY));
        let e = self.b.ins().iadd(self.regs, off);
        let field = if write { TLB_WRITE } else { TLB_READ };
        let tag = self.b.ins().load(types::I64, flags, e, offset as i32 + field as i32);
        let page_mask = i64::from(!((1u32 << page) - 1));
        let key = self.b.ins().band_imm_u(va, page_mask | (w - 1));
        let miss = self.b.ins().icmp(IntCC::NotEqual, key, tag);
        let (hit, cold) = (self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(cold);
        self.b.ins().brif(miss, cold, &[], hit, &[]);
        self.b.switch_to_block(cold);
        self.b.seal_block(cold);
        let s = self.b.ins().iconst(types::I64, i64::from(acc.miss));
        self.b.def_var(self.exit, s);
        self.b.ins().jump(self.epi, &[]);
        self.b.switch_to_block(hit);
        self.b.seal_block(hit);
        let addend = self
            .b
            .ins()
            .load(types::I64, flags, e, offset as i32 + TLB_ADDEND as i32);
        let o = self.b.ins().iadd(va, addend);
        let o = self.b.ins().band_imm_u(o, (bytes as i64 - 1) & !(w - 1));
        self.b.ins().iadd(self.mem, o)
    }

    /// The unit at `p` as `acc` reads it, zero-extended to 64 bits.
    fn load_unit(&mut self, p: Value, acc: Acc) -> Value {
        let flags = MemFlagsData::trusted();
        let be = acc.order == Order::Be;
        match acc.w {
            W::B1 | W::B8 => self.b.ins().uload8(types::I64, flags, p, 0),
            W::B16 if be => {
                let h = self.b.ins().load(types::I16, flags, p, 0);
                let s = self.b.ins().bswap(h);
                self.b.ins().uextend(types::I64, s)
            }
            W::B16 => self.b.ins().uload16(types::I64, flags, p, 0),
            W::B32 if be => {
                let h = self.b.ins().load(types::I32, flags, p, 0);
                let s = self.b.ins().bswap(h);
                self.b.ins().uextend(types::I64, s)
            }
            W::B32 => self.b.ins().uload32(flags, p, 0),
            W::B64 => {
                let x = self.b.ins().load(types::I64, flags, p, 0);
                if be { self.b.ins().bswap(x) } else { x }
            }
        }
    }

    /// `x`'s low bits stored at `p` as `acc` writes them.
    fn store_unit(&mut self, p: Value, x: Value, acc: Acc) {
        let flags = MemFlagsData::trusted();
        let be = acc.order == Order::Be;
        match acc.w {
            W::B1 | W::B8 => {
                self.b.ins().istore8(flags, x, p, 0);
            }
            W::B16 if be => {
                let h = self.b.ins().ireduce(types::I16, x);
                let s = self.b.ins().bswap(h);
                self.b.ins().store(flags, s, p, 0);
            }
            W::B16 => {
                self.b.ins().istore16(flags, x, p, 0);
            }
            W::B32 if be => {
                let h = self.b.ins().ireduce(types::I32, x);
                let s = self.b.ins().bswap(h);
                self.b.ins().store(flags, s, p, 0);
            }
            W::B32 => {
                self.b.ins().istore32(flags, x, p, 0);
            }
            W::B64 => {
                let s = if be { self.b.ins().bswap(x) } else { x };
                self.b.ins().store(flags, s, p, 0);
            }
        }
    }

    /// The body with its resume points ([`Func::resumes`]): after the prologue, a `br_table` on the frame's entry to the
    /// body's start or to a block opened at each point (an entry out of range: the start). Nothing the body defines
    /// before a point is used after it (the builder's check), so each point's block is dominated by what it uses.
    fn resumable(&mut self, body: &[Inst], resumes: &[u32]) {
        let start = self.b.create_block();
        let points: Vec<Block> = resumes.iter().map(|_| self.b.create_block()).collect();
        let e = self
            .b
            .ins()
            .load(types::I32, MemFlagsData::trusted(), self.frame, ENTRY);
        let mut table = vec![self.b.func.dfg.block_call(start, &[])];
        for &p in &points {
            table.push(self.b.func.dfg.block_call(p, &[]));
        }
        let def = self.b.func.dfg.block_call(start, &[]);
        let jt = self.b.create_jump_table(ir::JumpTableData::new(def, &table));
        self.b.ins().br_table(e, jt);
        self.b.switch_to_block(start);
        self.dead = false;
        let mut next = 0;
        for (i, x) in body.iter().enumerate() {
            while next < resumes.len() && resumes[next] as usize == i {
                if !self.dead {
                    self.b.ins().jump(points[next], &[]);
                }
                self.b.switch_to_block(points[next]);
                self.dead = false;
                next += 1;
            }
            if self.dead {
                let blk = self.b.create_block();
                self.b.switch_to_block(blk);
                self.b.seal_block(blk);
                self.dead = false;
            }
            self.inst(x);
        }
    }

    fn insts(&mut self, v: &[Inst]) {
        for i in v {
            if self.dead {
                let blk = self.b.create_block();
                self.b.switch_to_block(blk);
                self.b.seal_block(blk);
                self.dead = false;
            }
            self.inst(i);
        }
    }

    /// `x` (an `i8` condition) as an `i64` 0 or 1.
    fn widen(&mut self, x: Value) -> Value {
        self.b.ins().uextend(types::I64, x)
    }

    /// A trampoline's result `r` (`word << 2 | code`) into `dst` and `ok`.
    fn unpack(&mut self, r: Value, dst: u32, ok: u32) {
        let v = self.b.ins().ushr_imm_u(r, i64::from(CODE_BITS));
        let c = self.b.ins().band_imm_u(r, CODE_MASK);
        self.def(dst, v);
        self.def(ok, c);
    }

    fn inst(&mut self, i: &Inst) {
        let flags = MemFlagsData::trusted();
        match i {
            Inst::Set(d, v) => {
                let x = self.val(*v);
                self.def(*d, x);
            }
            Inst::Bin(d, op, a, c) => {
                let (x, y) = (self.val(*a), self.val(*c));
                let ins = self.b.ins();
                let r = match op {
                    Bin::Add => ins.iadd(x, y),
                    Bin::Sub => ins.isub(x, y),
                    Bin::Mul => ins.imul(x, y),
                    Bin::And => ins.band(x, y),
                    Bin::Or => ins.bor(x, y),
                    Bin::Xor => ins.bxor(x, y),
                    // Cranelift's shifts take the amount modulo the type's width: `fold_bin`'s `& 63`
                    Bin::Shl => ins.ishl(x, y),
                    Bin::ShrU => ins.ushr(x, y),
                    Bin::ShrS => ins.sshr(x, y),
                    cmp => {
                        let cc = match cmp {
                            Bin::Eq => IntCC::Equal,
                            Bin::Ne => IntCC::NotEqual,
                            Bin::LtS => IntCC::SignedLessThan,
                            Bin::LtU => IntCC::UnsignedLessThan,
                            Bin::LeS => IntCC::SignedLessThanOrEqual,
                            Bin::LeU => IntCC::UnsignedLessThanOrEqual,
                            Bin::GtS => IntCC::SignedGreaterThan,
                            Bin::GtU => IntCC::UnsignedGreaterThan,
                            Bin::GeS => IntCC::SignedGreaterThanOrEqual,
                            _ => IntCC::UnsignedGreaterThanOrEqual,
                        };
                        let c = ins.icmp(cc, x, y);
                        self.widen(c)
                    }
                };
                self.def(*d, r);
            }
            Inst::Un(d, op, a) => {
                let x = self.val(*a);
                let r = match op {
                    Un::Sext(n) if *n == 0 || *n >= 64 => x,
                    Un::Sext(n) => {
                        let s = i64::from(64 - u32::from(*n));
                        let t = self.b.ins().ishl_imm_u(x, s);
                        self.b.ins().sshr_imm_u(t, s)
                    }
                    Un::Zext(n) if *n >= 64 => x,
                    Un::Zext(n) => self.b.ins().band_imm_u(x, (1i64 << n) - 1),
                    Un::Eqz => {
                        let c = self.b.ins().icmp_imm_s(IntCC::Equal, x, 0);
                        self.widen(c)
                    }
                    Un::Rev16 => {
                        let h = self.b.ins().ireduce(types::I16, x);
                        let r = self.b.ins().bitrev(h);
                        self.b.ins().uextend(types::I64, r)
                    }
                    Un::Clz => self.b.ins().clz(x),
                    Un::Popcnt => self.b.ins().popcnt(x),
                };
                self.def(*d, r);
            }
            Inst::Select(d, c, a, e) => {
                let (c, a, e) = (self.val(*c), self.val(*a), self.val(*e));
                let r = self.b.ins().select(c, a, e);
                self.def(*d, r);
            }
            Inst::Load(d, f) => {
                if self.home(*d) == Some(*f) {
                    return;
                }
                let r = self.load_field(*f);
                self.def(*d, r);
            }
            Inst::Store(f, v) => {
                // a home's write-back: it lives there already
                if let Val::V(x) = v
                    && self.home(*x) == Some(*f)
                {
                    return;
                }
                let x = self.val(*v);
                self.store_field(*f, x);
            }
            Inst::Read(d, a, acc) => {
                let p = self.unit_addr(*a, *acc, false);
                let r = self.load_unit(p, *acc);
                self.def(*d, r);
            }
            Inst::Write(a, v, acc) => {
                let x = self.val(*v);
                let p = self.unit_addr(*a, *acc, true);
                self.store_unit(p, x, *acc);
                if self.log {
                    // the unit's index, or the virtual address (`ngfxe_xlat::exec::written`)
                    let a = self.val(*a);
                    let mask = match G::MEM {
                        Mem::Flat { mask, .. } => mask as i64,
                        Mem::Tlb { .. } => 0xFFFF_FFFF,
                    };
                    let w = self.b.ins().band_imm_u(a, mask);
                    self.b.ins().call(self.imports.log, &[self.cb, w]);
                }
            }
            Inst::Attr(d, p) => {
                let p = self.val(*p);
                let len = G::ATTR.len.max(1);
                let i = if self.fits(p, len.trailing_zeros() as u8) {
                    p
                } else {
                    self.b.ins().band_imm_u(p, (len - 1) as i64)
                };
                let a = self.b.ins().iadd(self.frame, i);
                // the attributes change only between runs (the dispatcher's): a load the code may merge and move
                let r = self
                    .b
                    .ins()
                    .uload8(types::I64, flags.with_readonly(), a, attr_at::<G>());
                self.def(*d, r);
            }
            Inst::Fetched { dst, block, tag, lines } => {
                // the block's word: its tag and the lines asked for under one mask (one load, a mask and a comparison)
                let k = i32::from(*block) % G::MIRROR.len.max(1) as i32;
                let w = self.b.ins().uload32(flags, self.frame, mirror_at::<G>() + 4 * k);
                let m = self.b.ins().band_imm_u(w, 0xFF_FF00 | i64::from(*lines));
                let c = self
                    .b
                    .ins()
                    .icmp_imm_s(IntCC::Equal, m, i64::from(*tag) << 8 | i64::from(*lines));
                let r = self.widen(c);
                self.def(*dst, r);
            }
            Inst::Mirrored { dst, index, word } => {
                let len = G::MIRROR.len.max(1);
                let w = match index {
                    Val::C(i) => {
                        let at = 4 * (*i as usize & (len - 1)) as i32;
                        self.b.ins().uload32(flags, self.frame, mirror_at::<G>() + at)
                    }
                    Val::V(_) => {
                        let i = self.val(*index);
                        let i = if self.fits(i, len.trailing_zeros() as u8) {
                            i
                        } else {
                            self.b.ins().band_imm_u(i, (len - 1) as i64)
                        };
                        let i = self.b.ins().ishl_imm_u(i, 2);
                        let a = self.b.ins().iadd(self.frame, i);
                        self.b.ins().uload32(flags, a, mirror_at::<G>())
                    }
                };
                let x = self.val(*word);
                let c = self.b.ins().icmp(IntCC::Equal, w, x);
                let r = self.widen(c);
                self.def(*dst, r);
            }
            Inst::Ask { dst, a, b, what } => {
                let ask = self
                    .imports
                    .ask
                    .expect("a question's call, declared in a block that holds one");
                let (a, b) = (self.val(*a), self.val(*b));
                let what = self.b.ins().iconst(types::I64, i64::from(*what));
                let call = self.b.ins().call(ask, &[self.cb, self.frame, a, b, what]);
                let r = self.b.inst_results(call)[0];
                self.def(*dst, r);
            }
            Inst::Fill { dst, lo, hi, frozen } => {
                // the cache frozen: bit 31 of the end (a program address is 24 bits)
                let lo = self.b.ins().iconst(types::I64, i64::from(*lo));
                let hi = self.b.ins().iconst(types::I64, fill_end(*hi, *frozen));
                let call = self.b.ins().call(self.imports.fill, &[self.cb, self.frame, lo, hi]);
                let r = self.b.inst_results(call)[0];
                self.def(*dst, r);
            }
            Inst::Waits { dst } => {
                let waits = self
                    .imports
                    .waits
                    .expect("a bundle's waits' call, declared in a block that holds one");
                let call = self.b.ins().call(waits, &[self.cb, self.frame]);
                let r = self.b.inst_results(call)[0];
                self.def(*dst, r);
            }
            Inst::PortRead { dst, ok, port, at } => {
                let p = self.val(*port);
                let at = self.b.ins().iconst(types::I64, i64::from(*at));
                let call = self.b.ins().call(self.imports.read, &[self.cb, p, at]);
                let r = self.b.inst_results(call)[0];
                self.unpack(r, *dst, *ok);
            }
            Inst::Cross { dst, now, cycles } => {
                // below the frame's edge: 1, here; past it, the crossing's call (out of the hot path)
                let n = self.val(*now);
                let edge = self.b.ins().load(types::I64, MemFlagsData::trusted(), self.frame, EDGE);
                let below = self.b.ins().icmp(IntCC::UnsignedLessThan, n, edge);
                let (bc, bm) = (self.b.create_block(), self.b.create_block());
                self.b.append_block_param(bm, types::I64);
                self.b.set_cold_block(bc);
                let one = self.b.ins().iconst(types::I64, 1);
                self.b.ins().brif(below, bm, &[one.into()], bc, &[]);
                self.b.switch_to_block(bc);
                self.b.seal_block(bc);
                let c = self.b.ins().iconst(types::I64, i64::from(*cycles));
                let call = self.b.ins().call(self.imports.cross, &[self.cb, self.frame, n, c]);
                let r = self.b.inst_results(call)[0];
                self.b.ins().jump(bm, &[r.into()]);
                self.b.switch_to_block(bm);
                self.b.seal_block(bm);
                let r = self.b.block_params(bm)[0];
                self.def(*dst, r);
            }
            Inst::FarRead { dst, ok, word, at } => {
                let w = self.val(*word);
                let at = self.b.ins().iconst(types::I64, i64::from(*at));
                let call = self.b.ins().call(self.imports.far, &[self.cb, w, at]);
                let r = self.b.inst_results(call)[0];
                self.unpack(r, *dst, *ok);
            }
            Inst::FarRead2 { dst, ok, word, at } => {
                let far2 = self
                    .imports
                    .far2
                    .expect("a long far read's call, declared in a block that holds one");
                let w = self.val(*word);
                let at = self.b.ins().iconst(types::I64, i64::from(*at));
                let call = self.b.ins().call(far2, &[self.cb, w, at]);
                let r = self.b.inst_results(call)[0];
                self.unpack(r, *dst, *ok);
            }
            #[cfg(feature = "copr")]
            Inst::Copr {
                dst,
                dst2,
                ok,
                op,
                a,
                b,
                c,
            } => {
                match self.imports.copr {
                    // the guest's call, then its second result from the frame (the call wrote it there)
                    Some(copr) if G::COPR.len != 0 => {
                        let (a, b, c) = (self.val(*a), self.val(*b), self.val(*c));
                        let op = self.b.ins().iconst(types::I64, i64::from(*op));
                        let call = self.b.ins().call(copr, &[self.cb, self.frame, op, a, b, c]);
                        let r = self.b.inst_results(call)[0];
                        self.unpack(r, *dst, *ok);
                        let second = self.b.ins().load(types::I64, flags, self.frame, copr_at::<G>());
                        self.def(*dst2, second);
                    }
                    // a guest without a coprocessor: refused, nothing called
                    _ => {
                        let zero = self.b.ins().iconst(types::I64, 0);
                        self.def(*dst, zero);
                        self.def(*dst2, zero);
                        self.def(*ok, zero);
                    }
                }
            }
            Inst::FarWrite { ok, word, value, at } => {
                let far_write = self
                    .imports
                    .far_write
                    .expect("a far write's call, declared in a block that holds one");
                let (w, v) = (self.val(*word), self.val(*value));
                let at = self.b.ins().iconst(types::I64, i64::from(*at));
                let call = self.b.ins().call(far_write, &[self.cb, self.frame, w, v, at]);
                let r = self.b.inst_results(call)[0];
                self.def(*ok, r);
            }
            Inst::PortWrite { ok, port, value, at } => {
                let (p, v) = (self.val(*port), self.val(*value));
                let at = self.b.ins().iconst(types::I64, i64::from(*at));
                let call = self.b.ins().call(self.imports.write, &[self.cb, p, v, at]);
                let r = self.b.inst_results(call)[0];
                self.def(*ok, r);
            }
            Inst::If(c, t, e) => {
                let c = self.val(*c);
                let (bt, be, bm) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                // an arm that only leaves the block (a guard's side exit, a taken branch's end) or fills a fetch's
                // misses (a call) is laid out off the hot path, so the bundles run on in a straight line
                if leaves(t) || fills(t) {
                    self.b.set_cold_block(bt);
                }
                if leaves(e) {
                    self.b.set_cold_block(be);
                }
                self.b.ins().brif(c, bt, &[], be, &[]);
                self.b.switch_to_block(bt);
                self.b.seal_block(bt);
                self.insts(t);
                if !self.dead {
                    self.b.ins().jump(bm, &[]);
                }
                self.dead = false;
                self.b.switch_to_block(be);
                self.b.seal_block(be);
                self.insts(e);
                if !self.dead {
                    self.b.ins().jump(bm, &[]);
                }
                self.dead = false;
                self.b.switch_to_block(bm);
            }
            Inst::Loop(body) => {
                let (head, exit) = (self.b.create_block(), self.b.create_block());
                self.b.ins().jump(head, &[]);
                self.b.switch_to_block(head);
                self.loops.push((head, exit));
                self.insts(body);
                if !self.dead {
                    self.b.ins().jump(head, &[]);
                }
                self.dead = false;
                self.loops.pop();
                self.b.switch_to_block(exit);
            }
            Inst::Continue(d) => {
                let i = self.loops.len().saturating_sub(1 + *d as usize);
                if let Some(&(head, _)) = self.loops.get(i) {
                    self.b.ins().jump(head, &[]);
                }
                self.dead = true;
            }
            Inst::Break(d) => {
                let i = self.loops.len().saturating_sub(1 + *d as usize);
                if let Some(&(_, exit)) = self.loops.get(i) {
                    self.b.ins().jump(exit, &[]);
                }
                self.dead = true;
            }
            Inst::Exit(site) => {
                let to = self.epi;
                // a chain point's exit carries its point for the executor's run
                let v = match self.chains.binary_search(site).ok() {
                    Some(k) => chain_exit(*site, k),
                    None => i64::from(*site),
                };
                let s = self.b.ins().iconst(types::I64, v);
                self.b.def_var(self.exit, s);
                self.b.ins().jump(to, &[]);
                self.dead = true;
            }
        }
    }
}

/// Whether a branch arm only leaves the block: it ends with an exit and holds no control of its own (a guard's side
/// exit, a taken flow change's end).
fn leaves(arm: &[Inst]) -> bool {
    matches!(arm.last(), Some(Inst::Exit(_))) && !arm.iter().any(|i| matches!(i, Inst::If(..) | Inst::Loop(_)))
}

/// Whether an `If`'s arm fills a fetch's misses (`Inst::Fill`) or asks the guest's model (`Inst::Ask`): a call, off the
/// path of the hits.
fn fills(arm: &[Inst]) -> bool {
    arm.iter().any(|i| matches!(i, Inst::Ask { .. })) || arm.first().is_some_and(|i| matches!(i, Inst::Fill { .. }))
}
