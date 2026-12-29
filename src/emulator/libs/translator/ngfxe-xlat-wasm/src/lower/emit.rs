// SPDX-License-Identifier: MPL-2.0

//! The emitter: a memory argument, a comparison's instruction, and `L`, which lowers the IR's instructions
//! into a function's code (the fields, the memory, the ports, the control, the exits).

use super::*;

/// A memory operand at `off` with the alignment hint `align` (log2 bytes).
pub(super) const fn ma(off: u32, align: u32) -> MemArg {
    MemArg {
        offset: off as u64,
        align,
        memory_index: 0,
    }
}

/// A comparison's wasm instruction (its `i32` result), or `None` for an operation that is not one.
const fn cmp_op(op: Bin) -> Option<I<'static>> {
    Some(match op {
        Bin::Eq => I::I64Eq,
        Bin::Ne => I::I64Ne,
        Bin::LtS => I::I64LtS,
        Bin::LtU => I::I64LtU,
        Bin::LeS => I::I64LeS,
        Bin::LeU => I::I64LeU,
        Bin::GtS => I::I64GtS,
        Bin::GtU => I::I64GtU,
        Bin::GeS => I::I64GeS,
        Bin::GeU => I::I64GeU,
        _ => return None,
    })
}

impl<G: Guest> L<'_, G> {
    /// The attribute table's offset in the frame ([`Guest::ATTR`]: the C55x's granules).
    const ATTR: u32 = (part_offset::<G::Part>() + G::ATTR.offset) as u32;
    /// The fetch mirror in the frame, a word a block (`Inst::Fetched`; [`Guest::MIRROR`]).
    const MIRROR: u32 = (part_offset::<G::Part>() + G::MIRROR.offset) as u32;
    /// The index mask of that mirror.
    const MIRROR_MASK: i32 = (if G::MIRROR.len == 0 { 1 } else { G::MIRROR.len } - 1) as i32;
    /// The index mask of the attribute table.
    const ATTR_MASK: i32 = (if G::ATTR.len == 0 { 1 } else { G::ATTR.len } - 1) as i32;
    /// The coprocessor's second result in the frame (`Inst::Copr`; `Guest::COPR`).
    #[cfg(feature = "copr")]
    const COPR_AT: u32 = (part_offset::<G::Part>() + G::COPR.offset) as u32;

    pub(super) fn i(&mut self, x: I<'_>) {
        x.encode(self.f);
    }

    fn val(&mut self, v: Val) {
        match v {
            Val::C(c) => self.i(I::I64Const(c)),
            // a variable that lives in its field: read there
            Val::V(x) if self.home(x).is_some() => {
                if let Some(f) = self.home(x) {
                    self.load_field(f);
                }
            }
            Val::V(x) => match self.pending.get_mut(x as usize).and_then(Option::take) {
                // a value used once: its expression here
                Some(d) => self.expr(&d),
                None => self.i(I::LocalGet(self.local(x))),
            },
        }
    }

    fn set(&mut self, d: u32) {
        self.i(I::LocalSet(self.local(d)));
    }

    /// Variable `x`'s home field, when it lives there.
    fn home(&self, x: u32) -> Option<Field> {
        self.homes.get(x as usize).copied().flatten()
    }

    /// Field `f` on the stack, zero-extended from its width.
    fn load_field(&mut self, f: Field) {
        let (base, off) = Self::field(f);
        self.i(I::LocalGet(base));
        self.i(match G::info(f).w {
            W::B1 | W::B8 => I::I64Load8U(ma(off, 0)),
            W::B16 => I::I64Load16U(ma(off, 1)),
            W::B32 => I::I64Load32U(ma(off, 2)),
            W::B64 => I::I64Load(ma(off, 3)),
        });
    }

    /// Field `f` takes the low bits of the `i64` on the stack, its base below it ([`L::def_begin`]'s). A flag (a bool
    /// of the register file) is normalised to 0 or 1, as the safe executor's `!= 0`: any other byte is an invalid bool.
    fn store_field(&mut self, f: Field) {
        let (_, off) = Self::field(f);
        let w = G::info(f).w;
        if w == W::B1 {
            self.i(I::I64Const(0));
            self.i(I::I64Ne);
            self.i(I::I64ExtendI32U);
        }
        self.i(match w {
            W::B1 | W::B8 => I::I64Store8(ma(off, 0)),
            W::B16 => I::I64Store16(ma(off, 1)),
            W::B32 => I::I64Store32(ma(off, 2)),
            W::B64 => I::I64Store(ma(off, 3)),
        });
    }

    /// Before a definition of `d`'s value: its home's base, when it lives in its field.
    fn def_begin(&mut self, d: u32) {
        if let Some(f) = self.home(d) {
            self.i(I::LocalGet(Self::field(f).0));
        }
    }

    /// After it, the value on the stack: into `d`'s home, or its local.
    fn def_end(&mut self, d: u32) {
        match self.home(d) {
            Some(f) => self.store_field(f),
            None => self.set(d),
        }
    }

    /// IR variable `x`'s local.
    fn local(&self, x: u32) -> u32 {
        VAR0 + self.map.get(x as usize).copied().unwrap_or(x)
    }

    /// Whether `v` is not 0, as an `i32` on the stack: a comparison or an `Eqz` used once as its own `i32`.
    fn cond(&mut self, v: Val) {
        if let Val::V(x) = v
            && let Some(d) = self.pending.get(x as usize).and_then(Option::as_ref)
        {
            match d {
                Inst::Bin(_, op, a, b) if cmp_op(*op).is_some() => {
                    let (op, a, b) = (*op, *a, *b);
                    self.pending[x as usize] = None;
                    self.val(a);
                    self.val(b);
                    if let Some(c) = cmp_op(op) {
                        self.i(c);
                    }
                    return;
                }
                Inst::Un(_, Un::Eqz, a) => {
                    // (a == 0) != 0: a's own condition, negated
                    let a = *a;
                    self.pending[x as usize] = None;
                    self.cond(a);
                    self.i(I::I32Eqz);
                    return;
                }
                Inst::Set(_, a) => {
                    let a = *a;
                    self.pending[x as usize] = None;
                    self.cond(a);
                    return;
                }
                // (a | b) != 0 is (a != 0) | (b != 0) whatever they hold; (a & b) != 0 so only of booleans
                Inst::Bin(_, op @ (Bin::Or | Bin::And), a, b)
                    if *op == Bin::Or || (self.boolean(*a) && self.boolean(*b)) =>
                {
                    let (op, a, b) = (*op, *a, *b);
                    self.pending[x as usize] = None;
                    self.cond(a);
                    self.cond(b);
                    self.i(if op == Bin::Or { I::I32Or } else { I::I32And });
                    return;
                }
                _ => {}
            }
        }
        match v {
            Val::C(c) => self.i(I::I32Const(i32::from(c != 0))),
            Val::V(_) => {
                self.val(v);
                self.i(I::I64Const(0));
                self.i(I::I64Ne);
            }
        }
    }

    /// Whether `v` is an or computed where it is read ([`L::or_terms`]).
    fn pending_or(&self, v: Val) -> bool {
        matches!(v, Val::V(x) if matches!(self.pending.get(x as usize), Some(Some(Inst::Bin(_, Bin::Or, ..)))))
    }

    /// Whether `v` holds 0 or 1 (a constant, or a value used once that is a comparison, an `Eqz` or a bitwise
    /// operation of such).
    fn boolean(&self, v: Val) -> bool {
        match v {
            Val::C(c) => c == 0 || c == 1,
            Val::V(x) => match self.pending.get(x as usize).and_then(Option::as_ref) {
                Some(Inst::Bin(_, op, a, b)) => {
                    cmp_op(*op).is_some()
                        || (matches!(op, Bin::And | Bin::Or | Bin::Xor) && self.boolean(*a) && self.boolean(*b))
                }
                Some(Inst::Un(_, Un::Eqz, _)) => true,
                Some(Inst::Set(_, a)) => self.boolean(*a),
                _ => false,
            },
        }
    }

    /// A pure definition's value on the stack (`Set`, `Bin`, `Un`, `Select`).
    fn expr(&mut self, x: &Inst) {
        match x {
            Inst::Set(_, v) => self.val(*v),
            Inst::Bin(_, op, a, b) => {
                self.val(*a);
                self.val(*b);
                match cmp_op(*op) {
                    Some(c) => {
                        self.i(c);
                        self.i(I::I64ExtendI32U);
                    }
                    None => self.i(match op {
                        Bin::Add => I::I64Add,
                        Bin::Sub => I::I64Sub,
                        Bin::Mul => I::I64Mul,
                        Bin::And => I::I64And,
                        Bin::Or => I::I64Or,
                        Bin::Xor => I::I64Xor,
                        // wasm's shifts take the count modulo 64, as the IR's
                        Bin::Shl => I::I64Shl,
                        Bin::ShrU => I::I64ShrU,
                        _ => I::I64ShrS,
                    }),
                }
            }
            Inst::Un(_, op, a) => {
                self.val(*a);
                self.un(*op);
            }
            Inst::Select(_, c, a, b) => {
                self.val(*a);
                self.val(*b);
                self.cond(*c);
                self.i(I::Select);
            }
            _ => {}
        }
    }

    /// Granule `p`'s attributes on the stack (`Inst::Attr`).
    fn attr(&mut self, p: Val) {
        self.i(I::LocalGet(FRAME));
        self.addr32(p, Self::ATTR_MASK);
        self.i(I::I32Add);
        self.i(I::I64Load8U(ma(Self::ATTR, 0)));
    }

    /// The terms of an or the condition `v` is, when it is one computed where it is read: its operands, an operand that
    /// is such an or itself in its terms' place, in order; taken from the pending values.
    fn or_terms(&mut self, v: Val, out: &mut Vec<Val>) -> bool {
        let Val::V(x) = v else { return false };
        let Some(Inst::Bin(_, Bin::Or, a, b)) = self.pending.get(x as usize).and_then(Option::as_ref) else {
            return false;
        };
        let (a, b) = (*a, *b);
        self.pending[x as usize] = None;
        for t in [a, b] {
            if !self.or_terms(t, out) {
                out.push(t);
            }
        }
        true
    }

    pub(super) fn depth(&self, want: Label) -> u32 {
        // the IR is well nested: every Break, Continue and Exit names a label that is open (the builder's invariant)
        let pos = self.labels.iter().rposition(|l| *l == want).unwrap_or(0);
        (self.labels.len() - 1 - pos) as u32
    }

    /// The value as an `i32` address, masked with `mask` — not where the mask is a power of two less one and its values
    /// fit in it already (`fits_of`).
    fn addr32(&mut self, v: Val, mask: i32) {
        match v {
            Val::C(c) => self.i(I::I32Const((c as i32) & mask)),
            Val::V(_) => {
                let ones = mask.count_ones();
                let fits = mask.trailing_ones() == ones && self.fits(v, ones);
                self.val(v);
                self.i(I::I32WrapI64);
                if !fits {
                    self.i(I::I32Const(mask));
                    self.i(I::I32And);
                }
            }
        }
    }

    /// Whether every value `v` takes fits in its low `bits` bits (`fits_of`).
    fn fits(&self, v: Val, bits: u32) -> bool {
        match v {
            Val::C(c) => bits >= 64 || (c >= 0 && c >> bits == 0),
            Val::V(x) => self.fit.get(x as usize).is_some_and(|&b| u32::from(b) <= bits),
        }
    }

    /// A field's base parameter and offset.
    fn field(f: Field) -> (u32, u32) {
        let i = G::info(f);
        let off = i.offset as u32;
        if i.frame { (FRAME, off) } else { (REGS, off) }
    }

    pub(super) fn insts(&mut self, v: &[Inst]) {
        for x in v {
            self.inst(x);
        }
    }

    /// **The body with its resume points** ([`ngfxe_xlat::ir::Func::resumes`]), entered as the desktop executor's
    /// lowering enters them: after the prologue, a `br_table` on the frame's entry to the body's start or to a resume
    /// point (an entry out of range: the start). Wasm branches only out of a construct, so each segment's code follows
    /// the end of a `block` of its own — `n + 1` of them nested, the innermost ended first, at the start — and a
    /// segment falls into the next. A resume point lies only between two top-level instructions of the body
    /// (`Builder::resume_point`: no arm or loop open), so every target is at the top level; and nothing the body
    /// defines before a point is used after it (the builder's check), so no segment reads a local an earlier one set,
    /// nor leaves a value on the stack across a point.
    pub(super) fn resumable(&mut self, body: &[Inst], resumes: &[u32]) {
        let n = resumes.len();
        for _ in 0..=n {
            self.i(I::Block(BlockType::Empty));
            self.labels.push(Label::Resume);
        }
        self.i(I::LocalGet(FRAME));
        self.i(I::I32Load(ma(F_ENTRY, 2)));
        // entry `k` ends the `k`-th block from the innermost: the start's (0) or the `k`-th point's
        let targets: Vec<u32> = (0..=n as u32).collect();
        self.i(I::BrTable(alloc::borrow::Cow::Owned(targets), 0));
        let mut next = 0;
        for (i, x) in body.iter().enumerate() {
            while next <= n && (next == 0 || resumes[next - 1] as usize == i) {
                self.labels.pop();
                self.i(I::End);
                next += 1;
            }
            self.inst(x);
        }
        // a point at the body's end (nothing after it runs: its segment is empty)
        while next <= n {
            self.labels.pop();
            self.i(I::End);
            next += 1;
        }
    }

    /// The byte address of the memory's unit at `a` for an access of `acc` ([`ngfxe_xlat::mem::Mem`]): a window's
    /// `mem + ((a & mask) << shift)` — the C55x's `mem + 2·(a & 0xFFFF)` (the mask where `a`'s values may exceed it).
    ///
    /// # Panics
    /// On an access the guest's layout does not fit ([`Mem::fits`]), or a window wider than 31 bits: a guest's bug.
    fn unit_addr(&mut self, a: Val, acc: Acc, write: bool) {
        assert!(G::MEM.fits(acc.bytes()), "an access the memory's layout does not fit");
        if let Mem::Tlb {
            offset,
            bits,
            page,
            bytes,
        } = G::MEM
            && acc.miss != 0
        {
            self.tlb_addr(a, acc, write, (offset, bits, page, bytes));
            return;
        }
        let (mask, shift) = G::MEM.own(acc.bytes());
        let mask = i32::try_from(mask).expect("a window of at most 2^31 units");
        let shift = i32::from(shift);
        self.i(I::LocalGet(MEM));
        match a {
            Val::C(c) => self.i(I::I32Const(((c as i32) & mask) << shift)),
            Val::V(_) => {
                self.addr32(a, mask);
                if shift != 0 {
                    self.i(I::I32Const(shift));
                    self.i(I::I32Shl);
                }
            }
        }
        self.i(I::I32Add);
    }

    /// **A soft TLB's access** ([`Mem::Tlb`], `unit_addr`'s): the virtual address in the exit's local (a scratch there:
    /// an exit sets it just before it branches out), its page's entry's address in the scratch local; the entry's read or
    /// write tag compared with the page's address and the access's misaligned bits — unequal, the miss's exit (its site
    /// in the exit's local, a branch to the exit's label); then the unit's address on the stack, from the entry's addend,
    /// masked to the memory and aligned to the access.
    fn tlb_addr(&mut self, a: Val, acc: Acc, write: bool, (offset, bits, page, bytes): (u32, u8, u8, usize)) {
        let w = i64::from(acc.bytes());
        self.val(a);
        self.i(I::I64Const(0xFFFF_FFFF));
        self.i(I::I64And);
        self.i(I::LocalTee(EXIT));
        self.i(I::I64Const(i64::from(page)));
        self.i(I::I64ShrU);
        self.i(I::I64Const((1i64 << bits) - 1));
        self.i(I::I64And);
        self.i(I::I32WrapI64);
        self.i(I::I32Const(TLB_ENTRY as i32));
        self.i(I::I32Mul);
        self.i(I::LocalGet(REGS));
        self.i(I::I32Add);
        self.i(I::LocalSet(SCRATCH));
        self.i(I::LocalGet(EXIT));
        self.i(I::I64Const(i64::from(!((1u32 << page) - 1)) | (w - 1)));
        self.i(I::I64And);
        self.i(I::LocalGet(SCRATCH));
        self.i(I::I64Load(ma(offset + if write { TLB_WRITE } else { TLB_READ }, 3)));
        self.i(I::I64Ne);
        self.i(I::If(BlockType::Empty));
        self.labels.push(Label::If);
        self.i(I::I64Const(i64::from(acc.miss)));
        self.i(I::LocalSet(EXIT));
        let depth = self.depth(Label::Exit);
        self.i(I::Br(depth));
        self.labels.pop();
        self.i(I::End);
        self.i(I::LocalGet(MEM));
        self.i(I::LocalGet(EXIT));
        self.i(I::LocalGet(SCRATCH));
        self.i(I::I64Load(ma(offset + TLB_ADDEND, 3)));
        self.i(I::I64Add);
        self.i(I::I64Const((bytes as i64 - 1) & !(w - 1)));
        self.i(I::I64And);
        self.i(I::I32WrapI64);
        self.i(I::I32Add);
    }

    /// The unit `acc` reads at the address on the stack, as an `i64` zero-extended.
    fn load_unit(&mut self, acc: Acc) {
        let be = acc.order == Order::Be;
        match acc.w {
            W::B1 | W::B8 => self.i(I::I64Load8U(ma(0, 0))),
            W::B16 if be => {
                self.i(I::I32Load16U(ma(0, 0)));
                self.swap16_loaded();
                self.i(I::I64ExtendI32U);
            }
            W::B16 => self.i(I::I64Load16U(ma(0, 0))),
            W::B32 if be => {
                self.i(I::I32Load(ma(0, 0)));
                self.swap32();
                self.i(I::I64ExtendI32U);
            }
            W::B32 => self.i(I::I64Load32U(ma(0, 0))),
            W::B64 => {
                self.i(I::I64Load(ma(0, 0)));
                if be {
                    self.swap64();
                }
            }
        }
    }

    /// The value `v`'s low bits (the access's width, swapped for a big-endian one) stored at the address on the stack.
    fn store_unit(&mut self, v: Val, acc: Acc) {
        let be = acc.order == Order::Be;
        match acc.w {
            W::B16 if be => {
                match v {
                    // a constant's bytes swapped here
                    Val::C(c) => self.i(I::I32Const(i32::from((c as u16).swap_bytes()))),
                    Val::V(_) => {
                        self.val(v);
                        self.i(I::I32WrapI64);
                        self.swap16_stored();
                    }
                }
                self.i(I::I32Store16(ma(0, 0)));
            }
            W::B32 if be => {
                self.val(v);
                self.i(I::I32WrapI64);
                self.swap32();
                self.i(I::I32Store(ma(0, 0)));
            }
            W::B64 if be => {
                self.val(v);
                self.swap64();
                self.i(I::I64Store(ma(0, 0)));
            }
            W::B1 | W::B8 => {
                self.val(v);
                self.i(I::I64Store8(ma(0, 0)));
            }
            W::B16 => {
                self.val(v);
                self.i(I::I64Store16(ma(0, 0)));
            }
            W::B32 => {
                self.val(v);
                self.i(I::I64Store32(ma(0, 0)));
            }
            W::B64 => {
                self.val(v);
                self.i(I::I64Store(ma(0, 0)));
            }
        }
    }

    /// The `i32` on the stack's four bytes reversed (the scratch local its temporary).
    fn swap32(&mut self) {
        // rotl(x, 8) & 0x00FF00FF | rotr(x, 8) & 0xFF00FF00
        self.i(I::LocalTee(SCRATCH));
        self.i(I::I32Const(8));
        self.i(I::I32Rotl);
        self.i(I::I32Const(0x00FF_00FF));
        self.i(I::I32And);
        self.i(I::LocalGet(SCRATCH));
        self.i(I::I32Const(8));
        self.i(I::I32Rotr);
        self.i(I::I32Const(0xFF00_FF00_u32 as i32));
        self.i(I::I32And);
        self.i(I::I32Or);
    }

    /// The `i64` on the stack's eight bytes reversed: its halves' bytes reversed and the halves exchanged (the exit's
    /// local its temporary — free inside an instruction's code: an exit sets it just before it branches out).
    fn swap64(&mut self) {
        self.i(I::LocalTee(EXIT));
        self.i(I::I32WrapI64);
        self.swap32();
        self.i(I::I64ExtendI32U);
        self.i(I::I64Const(32));
        self.i(I::I64Shl);
        self.i(I::LocalGet(EXIT));
        self.i(I::I64Const(32));
        self.i(I::I64ShrU);
        self.i(I::I32WrapI64);
        self.swap32();
        self.i(I::I64ExtendI32U);
        self.i(I::I64Or);
    }

    /// The 16-bit `i32` on the stack (a load's) with its two bytes swapped (a big-endian word read little-endian).
    fn swap16_loaded(&mut self) {
        self.i(I::LocalTee(SCRATCH));
        self.i(I::I32Const(8));
        self.i(I::I32ShrU);
        self.i(I::LocalGet(SCRATCH));
        self.i(I::I32Const(8));
        self.i(I::I32Shl);
        self.i(I::I32Or);
        self.i(I::I32Const(0xFFFF));
        self.i(I::I32And);
    }

    /// The `i32` on the stack's two low bytes swapped, for a 16-bit store (which keeps only the low 16 bits).
    fn swap16_stored(&mut self) {
        self.i(I::LocalTee(SCRATCH));
        self.i(I::I32Const(8));
        self.i(I::I32ShrU);
        self.i(I::I32Const(0xFF));
        self.i(I::I32And);
        self.i(I::LocalGet(SCRATCH));
        self.i(I::I32Const(8));
        self.i(I::I32Shl);
        self.i(I::I32Or);
    }

    /// A trampoline's packed result (`value << 2 | code`, [`ngfxe_xlat::exec::abi::pack`]) on the stack: `dst` its
    /// value, `ok` its code.
    fn unpack(&mut self, dst: u32, ok: u32) {
        self.i(I::LocalTee(self.local(dst)));
        self.i(I::I64Const(CODE_MASK));
        self.i(I::I64And);
        self.set(ok);
        self.i(I::LocalGet(self.local(dst)));
        self.i(I::I64Const(i64::from(CODE_BITS)));
        self.i(I::I64ShrU);
        self.set(dst);
    }

    fn inst(&mut self, x: &Inst) {
        match x {
            Inst::Set(d, _) | Inst::Bin(d, ..) | Inst::Un(d, ..) | Inst::Select(d, ..) => {
                if self.inl.get(*d as usize).copied().unwrap_or(false) {
                    // computed where it is read
                    if let Some(p) = self.pending.get_mut(*d as usize) {
                        *p = Some(x.clone());
                    }
                    return;
                }
                self.def_begin(*d);
                self.expr(x);
                self.def_end(*d);
            }
            Inst::Load(d, f) => {
                // a home's load: it lives there already
                if self.home(*d) == Some(*f) {
                    return;
                }
                self.def_begin(*d);
                self.load_field(*f);
                self.def_end(*d);
            }
            Inst::Store(f, v) => {
                // a home's write-back: it lives there already
                if let Val::V(x) = v
                    && self.home(*x) == Some(*f)
                {
                    return;
                }
                let (base, _) = Self::field(*f);
                self.i(I::LocalGet(base));
                self.val(*v);
                self.store_field(*f);
            }
            Inst::Read(d, a, acc) => {
                // a TLB's miss branches out before the definition begins (its home's base not on the stack then)
                if matches!(G::MEM, Mem::Tlb { .. }) {
                    self.unit_addr(*a, *acc, false);
                    self.load_unit(*acc);
                    self.i(I::LocalSet(EXIT));
                    self.def_begin(*d);
                    self.i(I::LocalGet(EXIT));
                    self.def_end(*d);
                } else {
                    self.def_begin(*d);
                    self.unit_addr(*a, *acc, false);
                    self.load_unit(*acc);
                    self.def_end(*d);
                }
            }
            Inst::Write(a, v, acc) => {
                self.unit_addr(*a, *acc, true);
                self.store_unit(*v, *acc);
                if self.opts.log_writes {
                    // the unit's index, or the virtual address (`ngfxe_xlat::exec::written`)
                    self.i(I::LocalGet(CB));
                    match G::MEM {
                        Mem::Flat { mask, .. } => {
                            self.addr32(*a, i32::try_from(mask).expect("a window of at most 2^31 units"));
                        }
                        Mem::Tlb { .. } => {
                            self.val(*a);
                            self.i(I::I32WrapI64);
                        }
                    }
                    self.i(I::Call(LOG_WRITE));
                }
            }
            Inst::Attr(d, p) => {
                self.def_begin(*d);
                self.attr(*p);
                self.def_end(*d);
            }
            Inst::Fetched { dst, block, tag, lines } => {
                // the block's word of the mirror: its tag and the lines asked for under one mask (one load, a mask and
                // a comparison, where the tag's and the validity bits' were two loads and two comparisons)
                let b = u32::from(*block);
                self.def_begin(*dst);
                self.i(I::LocalGet(FRAME));
                self.i(I::I64Load32U(ma(Self::MIRROR + 4 * b, 2)));
                self.i(I::I64Const(0xFF_FF00 | i64::from(*lines)));
                self.i(I::I64And);
                self.i(I::I64Const(i64::from(*tag) << 8 | i64::from(*lines)));
                self.i(I::I64Eq);
                self.i(I::I64ExtendI32U);
                self.def_end(*dst);
            }
            Inst::Mirrored { dst, index, word } => {
                self.def_begin(*dst);
                self.i(I::LocalGet(FRAME));
                let at = match index {
                    Val::C(i) => 4 * (*i as u32 & Self::MIRROR_MASK as u32),
                    Val::V(_) => {
                        self.addr32(*index, Self::MIRROR_MASK);
                        self.i(I::I32Const(2));
                        self.i(I::I32Shl);
                        self.i(I::I32Add);
                        0
                    }
                };
                self.i(I::I64Load32U(ma(Self::MIRROR + at, 2)));
                self.val(*word);
                self.i(I::I64Eq);
                self.i(I::I64ExtendI32U);
                self.def_end(*dst);
            }
            Inst::Ask { dst, a, b, what } => {
                // its module imports the call ([`optional_imports`])
                self.def_begin(*dst);
                self.i(I::LocalGet(CB));
                self.i(I::LocalGet(FRAME));
                self.val(*a);
                self.val(*b);
                self.i(I::I64Const(i64::from(*what)));
                self.i(I::Call(ASK));
                self.def_end(*dst);
            }
            Inst::Fill { dst, lo, hi, frozen } => {
                // the cache frozen: bit 31 of the end (a program address is 24 bits)
                self.def_begin(*dst);
                self.i(I::LocalGet(CB));
                self.i(I::LocalGet(FRAME));
                self.i(I::I64Const(i64::from(*lo)));
                self.i(I::I64Const(fill_end(*hi, *frozen)));
                self.i(I::Call(FILL));
                self.def_end(*dst);
            }
            Inst::Waits { dst } => {
                // its module imports the call ([`optional_imports`])
                self.def_begin(*dst);
                self.i(I::LocalGet(CB));
                self.i(I::LocalGet(FRAME));
                self.i(I::Call(WAITS));
                self.def_end(*dst);
            }
            Inst::PortRead { dst, ok, port, at } => {
                self.i(I::LocalGet(CB));
                self.val(*port);
                self.i(I::I64Const(i64::from(*at)));
                self.i(I::Call(PORT_READ));
                self.unpack(*dst, *ok);
            }
            Inst::Cross { dst, now, cycles } => {
                // below the frame's edge: 1; past it, the crossing's call -- the counter's value once, kept in `dst`'s
                // own local until the result takes it (an `i64`, never inlined: the instruction is not pure; a value
                // used once is its expression at its one use, which `val` takes)
                let d = self.local(*dst);
                self.val(*now);
                self.i(I::LocalTee(d));
                self.i(I::LocalGet(FRAME));
                self.i(I::I64Load(ma(F_EDGE, 3)));
                self.i(I::I64LtU);
                self.i(I::If(BlockType::Result(ValType::I64)));
                self.i(I::I64Const(1));
                self.i(I::Else);
                self.i(I::LocalGet(CB));
                self.i(I::LocalGet(FRAME));
                self.i(I::LocalGet(d));
                self.i(I::I64Const(i64::from(*cycles)));
                self.i(I::Call(CROSS));
                self.i(I::End);
                self.i(I::LocalSet(d));
            }
            Inst::FarRead { dst, ok, word, at } => {
                self.i(I::LocalGet(CB));
                self.val(*word);
                self.i(I::I64Const(i64::from(*at)));
                self.i(I::Call(FAR_READ));
                self.unpack(*dst, *ok);
            }
            Inst::FarRead2 { dst, ok, word, at } => {
                // its module imports the call ([`optional_imports`])
                self.i(I::LocalGet(CB));
                self.val(*word);
                self.i(I::I64Const(i64::from(*at)));
                self.i(I::Call(FAR_READ2));
                self.unpack(*dst, *ok);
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
                if G::COPR.len == 0 {
                    // a guest without a coprocessor: refused, nothing called
                    for d in [*dst, *dst2, *ok] {
                        self.def_begin(d);
                        self.i(I::I64Const(0));
                        self.def_end(d);
                    }
                } else {
                    // the guest's call (its module imports it), then its second result from the frame
                    self.i(I::LocalGet(CB));
                    self.i(I::LocalGet(FRAME));
                    self.i(I::I64Const(i64::from(*op)));
                    self.val(*a);
                    self.val(*b);
                    self.val(*c);
                    self.i(I::Call(COPR));
                    self.unpack(*dst, *ok);
                    self.def_begin(*dst2);
                    self.i(I::LocalGet(FRAME));
                    self.i(I::I64Load(ma(Self::COPR_AT, 3)));
                    self.def_end(*dst2);
                }
            }
            Inst::FarWrite { ok, word, value, at } => {
                // its module imports the call ([`optional_imports`])
                self.i(I::LocalGet(CB));
                self.i(I::LocalGet(FRAME));
                self.val(*word);
                self.val(*value);
                self.i(I::I64Const(i64::from(*at)));
                self.i(I::Call(FAR_WRITE));
                self.set(*ok);
            }
            Inst::PortWrite { ok, port, value, at } => {
                self.i(I::LocalGet(CB));
                self.val(*port);
                self.val(*value);
                self.i(I::I64Const(i64::from(*at)));
                self.i(I::Call(PORT_WRITE));
                self.set(*ok);
            }
            Inst::If(c, t, e) if e.is_empty() && self.pending_or(*c) => {
                // a branch a term to the arm (the first that fails taking it, the rest not computed
                // -- in JavaScriptCore's optimising tier each term's comparison then its branch, no `setcc`, `movzx` and
                // `or` a term): block $skip { block $take { t0 br_if $take; t1 br_if $take; ... br $skip } <the arm> }
                let mut terms = Vec::new();
                self.or_terms(*c, &mut terms);
                self.i(I::Block(BlockType::Empty));
                self.labels.push(Label::If);
                self.i(I::Block(BlockType::Empty));
                self.labels.push(Label::If);
                for t in terms {
                    self.cond(t);
                    self.i(I::BrIf(0));
                }
                self.i(I::Br(1));
                self.labels.pop();
                self.i(I::End);
                self.insts(t);
                self.labels.pop();
                self.i(I::End);
            }
            Inst::If(c, t, e) => {
                self.cond(*c);
                self.i(I::If(BlockType::Empty));
                self.labels.push(Label::If);
                self.insts(t);
                if !e.is_empty() {
                    self.i(I::Else);
                    self.insts(e);
                }
                self.labels.pop();
                self.i(I::End);
            }
            Inst::Loop(body) => {
                let k = self.loops;
                self.loops += 1;
                self.i(I::Block(BlockType::Empty));
                self.labels.push(Label::Brk(k));
                self.i(I::Loop(BlockType::Empty));
                self.labels.push(Label::Cont(k));
                self.insts(body);
                self.i(I::Br(0));
                self.labels.pop();
                self.i(I::End);
                self.labels.pop();
                self.i(I::End);
                self.loops -= 1;
            }
            Inst::Continue(d) => {
                let k = self.loops.saturating_sub(1 + *d);
                let depth = self.depth(Label::Cont(k));
                self.i(I::Br(depth));
            }
            Inst::Break(d) => {
                let k = self.loops.saturating_sub(1 + *d);
                let depth = self.depth(Label::Brk(k));
                self.i(I::Br(depth));
            }
            Inst::Exit(site) => {
                let v = match self.chains.binary_search(site) {
                    Ok(k) => chain_exit(*site, k),
                    Err(_) => i64::from(*site),
                };
                self.i(I::I64Const(v));
                self.i(I::LocalSet(EXIT));
                let depth = self.depth(Label::Exit);
                self.i(I::Br(depth));
            }
        }
    }

    /// A unary operation on the `i64` on the stack ([`ngfxe_xlat::ir::fold_un`]'s semantics).
    fn un(&mut self, op: Un) {
        match op {
            Un::Sext(0 | 64..) | Un::Zext(64..) => {}
            Un::Sext(8) => self.i(I::I64Extend8S),
            Un::Sext(16) => self.i(I::I64Extend16S),
            Un::Sext(32) => self.i(I::I64Extend32S),
            Un::Sext(n) => {
                let s = i64::from(64 - u32::from(n));
                self.i(I::I64Const(s));
                self.i(I::I64Shl);
                self.i(I::I64Const(s));
                self.i(I::I64ShrS);
            }
            Un::Zext(n) => {
                self.i(I::I64Const((1i64 << n) - 1));
                self.i(I::I64And);
            }
            Un::Eqz => {
                self.i(I::I64Eqz);
                self.i(I::I64ExtendI32U);
            }
            Un::Rev16 => {
                self.i(I::I32WrapI64);
                for (sh, m) in [(1, 0x5555), (2, 0x3333), (4, 0x0F0F), (8, 0x00FF)] {
                    self.i(I::LocalTee(SCRATCH));
                    self.i(I::I32Const(sh));
                    self.i(I::I32ShrU);
                    self.i(I::I32Const(m));
                    self.i(I::I32And);
                    self.i(I::LocalGet(SCRATCH));
                    self.i(I::I32Const(m));
                    self.i(I::I32And);
                    self.i(I::I32Const(sh));
                    self.i(I::I32Shl);
                    self.i(I::I32Or);
                }
                self.i(I::I32Const(0xFFFF));
                self.i(I::I32And);
                self.i(I::I64ExtendI32U);
            }
            Un::Clz => self.i(I::I64Clz),
            Un::Popcnt => self.i(I::I64Popcnt),
        }
    }
}
