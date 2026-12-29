// SPDX-License-Identifier: MPL-2.0

//! The safe executor: [`Code`], the flat form of register-machine operations a block is lowered to by [`lower`] (every
//! value a slot, the variables then the block's constants; structured control as jumps; every exit a jump to the shared
//! epilogue), and [`Safe`], which runs it.

use super::*;

/// One operation of the flat form; every operand a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Mov(u32, u32),
    Bin(Bin, u32, u32, u32),
    Sext(u32, u32, u8),
    Zext(u32, u32, u8),
    Eqz(u32, u32),
    Rev16(u32, u32),
    Un(Un, u32, u32),
    Sel(u32, u32, u32, u32),
    Ld(u32, Field),
    St(Field, u32),
    /// A memory read: `dst`, the address, the access.
    Rd(u32, u32, Acc),
    /// A memory write: the address, the value, the access.
    Wr(u32, u32, Acc),
    Attr(u32, u32),
    PortRd(u32, u32, u32, u32),
    FarRd(u32, u32, u32, u32),
    /// Two units read outside the fast path in one access ([`Guest::far_read2`]): `dst`, `ok`, the address, the origin.
    FarRd2(u32, u32, u32, u32),
    PortWr(u32, u32, u32, u32),
    /// A write outside the fast path ([`Guest::far_write`]): `ok`, the address, the value, the origin.
    FarWr(u32, u32, u32, u32),
    /// The cache block's check: `dst`, block, tag, lines.
    Fetched(u32, u8, u16, u8),
    /// The mirror's word compared ([`Guest::mirror`]): `dst`, the index, the value.
    Mirrored(u32, u32, u32),
    /// A question to the guest's model ([`Guest::ask`]): `dst`, its operands, its constant.
    Ask(u32, u32, u32, u32),
    /// A bundle's own fetch, its misses filled ([`Guest::fill`]): `dst`, its first byte, its end, the cache frozen.
    Fill(u32, u32, u32, bool),
    /// A bundle's waits taken in the block ([`Guest::waits`]): `dst`.
    Waits(u32),
    /// The step crossed inside the block ([`cross_in`]): `dst`, the counter now, the budget in cycles.
    Cross(u32, u32, bool),
    /// A coprocessor's operation ([`Guest::copr`]): its operands in [`Code::coprs`] at this index.
    #[cfg(feature = "copr")]
    Copr(u32),
    /// Jump unless the slot is non-zero.
    Jz(u32, u32),
    Jmp(u32),
    /// Leave at exit site `n`: the epilogue, then return `n`.
    Exit(u16),
    /// The epilogue's end: return the exit site.
    Ret,
    /// After the prologue: on to the resume point the frame's `entry` names (`Code::entries`), else on.
    Entry,
}

/// A block in the flat form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    ops: Vec<Op>,
    /// The constants, which take the slots after the variables.
    consts: Vec<i64>,
    nvars: u32,
    /// Where the epilogue starts.
    epilogue: u32,
    /// Where each resume point starts (entry `n` at `entries[n - 1]`).
    entries: Vec<u32>,
    /// Each operation inside a loop (the `ops` feature's count).
    #[cfg(feature = "ops")]
    in_loop: Vec<bool>,
    /// The coprocessor's operations' operands, apart so that an operation keeps its size.
    #[cfg(feature = "copr")]
    coprs: Vec<CoprArgs>,
}

/// A coprocessor's operation's slots and constant ([`Op::Copr`]): its results' and code's, its operation, its operands'.
#[cfg(feature = "copr")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CoprArgs {
    dst: u32,
    dst2: u32,
    ok: u32,
    op: u32,
    a: u32,
    b: u32,
    c: u32,
}

impl Code {
    /// The operations it holds (a size).
    #[must_use]
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// The lowering's state.
struct Lower {
    ops: Vec<Op>,
    consts: Vec<i64>,
    const_slot: FxMap<i64, u32>,
    nvars: u32,
    /// The open loops: their heads and the jumps out of them to patch.
    loops: Vec<(u32, Vec<usize>)>,
    /// Every loop's operations, `[head, end)` (the `ops` feature's count).
    #[cfg(feature = "ops")]
    ranges: Vec<(u32, u32)>,
    /// The coprocessor's operations' operands ([`Code::coprs`]).
    #[cfg(feature = "copr")]
    coprs: Vec<CoprArgs>,
}

impl Lower {
    fn slot(&mut self, v: Val) -> u32 {
        match v {
            Val::V(x) => x,
            Val::C(c) => {
                if let Some(&s) = self.const_slot.get(&c) {
                    return s;
                }
                let s = self.nvars + self.consts.len() as u32;
                self.consts.push(c);
                self.const_slot.insert(c, s);
                s
            }
        }
    }

    fn here(&self) -> u32 {
        self.ops.len() as u32
    }

    fn block(&mut self, xs: &[Inst]) {
        for x in xs {
            self.inst(x);
        }
    }

    fn inst(&mut self, x: &Inst) {
        match x {
            Inst::Set(d, a) => {
                let a = self.slot(*a);
                self.ops.push(Op::Mov(*d, a));
            }
            Inst::Bin(d, op, a, b) => {
                let (a, b) = (self.slot(*a), self.slot(*b));
                self.ops.push(Op::Bin(*op, *d, a, b));
            }
            Inst::Un(d, op, a) => {
                let a = self.slot(*a);
                self.ops.push(match *op {
                    Un::Sext(n) => Op::Sext(*d, a, n),
                    Un::Zext(n) => Op::Zext(*d, a, n),
                    Un::Eqz => Op::Eqz(*d, a),
                    Un::Rev16 => Op::Rev16(*d, a),
                    Un::Clz | Un::Popcnt => Op::Un(*op, *d, a),
                });
            }
            Inst::Select(d, c, a, b) => {
                let (c, a, b) = (self.slot(*c), self.slot(*a), self.slot(*b));
                self.ops.push(Op::Sel(*d, c, a, b));
            }
            Inst::Load(d, f) => self.ops.push(Op::Ld(*d, *f)),
            Inst::Store(f, a) => {
                let a = self.slot(*a);
                self.ops.push(Op::St(*f, a));
            }
            Inst::Read(d, a, acc) => {
                let a = self.slot(*a);
                self.ops.push(Op::Rd(*d, a, *acc));
            }
            Inst::Write(a, v, acc) => {
                let (a, v) = (self.slot(*a), self.slot(*v));
                self.ops.push(Op::Wr(a, v, *acc));
            }
            Inst::Attr(d, p) => {
                let p = self.slot(*p);
                self.ops.push(Op::Attr(*d, p));
            }
            Inst::PortRead { dst, ok, port, at } => {
                let p = self.slot(*port);
                self.ops.push(Op::PortRd(*dst, *ok, p, *at));
            }
            Inst::FarRead { dst, ok, word, at } => {
                let w = self.slot(*word);
                self.ops.push(Op::FarRd(*dst, *ok, w, *at));
            }
            Inst::FarRead2 { dst, ok, word, at } => {
                let w = self.slot(*word);
                self.ops.push(Op::FarRd2(*dst, *ok, w, *at));
            }
            Inst::FarWrite { ok, word, value, at } => {
                let (w, v) = (self.slot(*word), self.slot(*value));
                self.ops.push(Op::FarWr(*ok, w, v, *at));
            }
            Inst::PortWrite { ok, port, value, at } => {
                let (p, v) = (self.slot(*port), self.slot(*value));
                self.ops.push(Op::PortWr(*ok, p, v, *at));
            }
            Inst::Fetched { dst, block, tag, lines } => self.ops.push(Op::Fetched(*dst, *block, *tag, *lines)),
            Inst::Fill { dst, lo, hi, frozen } => self.ops.push(Op::Fill(*dst, *lo, *hi, *frozen)),
            Inst::Waits { dst } => self.ops.push(Op::Waits(*dst)),
            Inst::Mirrored { dst, index, word } => {
                let (i, w) = (self.slot(*index), self.slot(*word));
                self.ops.push(Op::Mirrored(*dst, i, w));
            }
            Inst::Ask { dst, a, b, what } => {
                let (a, b) = (self.slot(*a), self.slot(*b));
                self.ops.push(Op::Ask(*dst, a, b, *what));
            }
            Inst::Cross { dst, now, cycles } => {
                let n = self.slot(*now);
                self.ops.push(Op::Cross(*dst, n, *cycles));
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
                let (a, b, c) = (self.slot(*a), self.slot(*b), self.slot(*c));
                let i = self.coprs.len() as u32;
                self.coprs.push(CoprArgs {
                    dst: *dst,
                    dst2: *dst2,
                    ok: *ok,
                    op: *op,
                    a,
                    b,
                    c,
                });
                self.ops.push(Op::Copr(i));
            }
            Inst::If(c, t, e) => {
                let c = self.slot(*c);
                let jz = self.ops.len();
                self.ops.push(Op::Jz(c, 0));
                self.block(t);
                if e.is_empty() {
                    let end = self.here();
                    self.ops[jz] = Op::Jz(c, end);
                } else {
                    let jmp = self.ops.len();
                    self.ops.push(Op::Jmp(0));
                    let other = self.here();
                    self.ops[jz] = Op::Jz(c, other);
                    self.block(e);
                    let end = self.here();
                    self.ops[jmp] = Op::Jmp(end);
                }
            }
            Inst::Loop(body) => {
                let head = self.here();
                self.loops.push((head, Vec::new()));
                self.block(body);
                self.ops.push(Op::Jmp(head));
                let end = self.here();
                #[cfg(feature = "ops")]
                self.ranges.push((head, end));
                if let Some((_, outs)) = self.loops.pop() {
                    for at in outs {
                        self.ops[at] = Op::Jmp(end);
                    }
                }
            }
            Inst::Continue(d) => {
                let i = self.loops.len().saturating_sub(1 + *d as usize);
                let head = self.loops.get(i).map_or(0, |l| l.0);
                self.ops.push(Op::Jmp(head));
            }
            Inst::Break(d) => {
                let i = self.loops.len().saturating_sub(1 + *d as usize);
                let at = self.ops.len();
                self.ops.push(Op::Jmp(0));
                if let Some(l) = self.loops.get_mut(i) {
                    l.1.push(at);
                }
            }
            Inst::Exit(site) => self.ops.push(Op::Exit(*site)),
        }
    }
}

/// Lowers `f` into the flat form.
#[must_use]
fn lower(f: &Func) -> Code {
    let mut l = Lower {
        ops: Vec::new(),
        consts: Vec::new(),
        const_slot: FxMap::default(),
        nvars: f.nvars,
        loops: Vec::new(),
        #[cfg(feature = "ops")]
        ranges: Vec::new(),
        #[cfg(feature = "copr")]
        coprs: Vec::new(),
    };
    l.block(&f.prologue);
    if !f.resumes.is_empty() {
        l.ops.push(Op::Entry);
    }
    let mut entries = alloc::vec![0u32; f.resumes.len()];
    for (i, x) in f.body.iter().enumerate() {
        for (k, &r) in f.resumes.iter().enumerate() {
            if r as usize == i {
                entries[k] = l.here();
            }
        }
        l.inst(x);
    }
    // falling off the body's end is not a way out (the frontend ends every path with an exit); site 0 if it were
    l.ops.push(Op::Exit(0));
    let epilogue = l.here();
    l.block(&f.epilogue);
    l.ops.push(Op::Ret);
    #[cfg(feature = "ops")]
    let in_loop = {
        let mut v = alloc::vec![false; l.ops.len()];
        for &(a, b) in &l.ranges {
            for x in v.iter_mut().take(b as usize).skip(a as usize) {
                *x = true;
            }
        }
        v
    };
    Code {
        ops: l.ops,
        consts: l.consts,
        nvars: f.nvars,
        epilogue,
        entries,
        #[cfg(feature = "ops")]
        in_loop,
        #[cfg(feature = "copr")]
        coprs: l.coprs,
    }
}

/// The offset of the unit an access of `acc` at `a` reaches in the run's memory ([`Guest::MEM`]): a window's at
/// once; a TLB's from its entry when the entry maps the access's page for it (the read or the write tag,
/// `crate::mem::Mem::tlb_key`), else `None`: the access misses. One with no miss is the run's memory's
/// (`crate::mem::Mem::own`).
#[inline]
fn unit<G: Guest>(regs: &G::Regs, a: i64, acc: Acc, write: bool) -> Option<usize> {
    match G::MEM {
        Mem::Flat { .. } => Some(G::MEM.offset(a, 0, acc.bytes())),
        Mem::Tlb { .. } if acc.miss == 0 => Some(G::MEM.offset(a, 0, acc.bytes())),
        Mem::Tlb { .. } => {
            let (i, key) = G::MEM.tlb_key(a, acc.bytes());
            let e = G::tlb(regs).get(i)?;
            let tag = if write { e.write } else { e.read };
            (tag == key).then(|| G::MEM.offset(a, e.addend, acc.bytes()))
        }
    }
}

/// The safe-Rust executor for every [`Guest`]: blocks in the flat form, run over slots it keeps between runs.
#[derive(Default)]
pub struct Safe {
    slots: Vec<i64>,
    /// The operations of the flat form it ran (the `ops` feature: a measurement's count).
    #[cfg(feature = "ops")]
    pub ops: u64,
    /// … by kind ([`op_kind`]).
    #[cfg(feature = "ops")]
    pub ops_by: Vec<u64>,
    /// … inside a loop of a block's.
    #[cfg(feature = "ops")]
    pub ops_loop: u64,
}

/// The kinds the `ops` feature counts ([`op_kind`]): the coprocessor's operation one more with the feature `copr`.
#[cfg(feature = "ops")]
pub const OP_KINDS: usize = OP_BASE.len() + if cfg!(feature = "copr") { 1 } else { 0 };

/// The names of the kinds the `ops` feature counts.
#[cfg(feature = "ops")]
const OP_NAMES: [&str; OP_KINDS] = {
    let mut names = [""; OP_KINDS];
    let mut i = 0;
    while i < OP_BASE.len() {
        names[i] = OP_BASE[i];
        i += 1;
    }
    if OP_KINDS > OP_BASE.len() {
        names[OP_BASE.len()] = "copr";
    }
    names
};

/// The kinds every build counts.
#[cfg(feature = "ops")]
const OP_BASE: [&str; 47] = [
    "mov",
    "add",
    "sub",
    "mul",
    "and",
    "or",
    "xor",
    "shl",
    "shru",
    "shrs",
    "eq",
    "ne",
    "lt.s",
    "lt.u",
    "le.s",
    "le.u",
    "gt.s",
    "gt.u",
    "ge.s",
    "ge.u",
    "sext",
    "zext",
    "eqz",
    "rev16",
    "un",
    "select",
    "load",
    "store",
    "read",
    "write",
    "attr",
    "port read",
    "far read",
    "port write",
    "fetched",
    "fill",
    "jz",
    "jmp",
    "exit",
    "ret",
    "entry",
    "cross",
    "far read2",
    "waits",
    "far write",
    "mirrored",
    "ask",
];

/// An operation's kind, for the `ops` feature's counts.
#[cfg(feature = "ops")]
const fn op_kind(op: &Op) -> usize {
    match op {
        Op::Mov(..) => 0,
        Op::Bin(b, ..) => {
            1 + match b {
                Bin::Add => 0,
                Bin::Sub => 1,
                Bin::Mul => 2,
                Bin::And => 3,
                Bin::Or => 4,
                Bin::Xor => 5,
                Bin::Shl => 6,
                Bin::ShrU => 7,
                Bin::ShrS => 8,
                Bin::Eq => 9,
                Bin::Ne => 10,
                Bin::LtS => 11,
                Bin::LtU => 12,
                Bin::LeS => 13,
                Bin::LeU => 14,
                Bin::GtS => 15,
                Bin::GtU => 16,
                Bin::GeS => 17,
                Bin::GeU => 18,
            }
        }
        Op::Sext(..) => 20,
        Op::Zext(..) => 21,
        Op::Eqz(..) => 22,
        Op::Rev16(..) => 23,
        Op::Un(..) => 24,
        Op::Sel(..) => 25,
        Op::Ld(..) => 26,
        Op::St(..) => 27,
        Op::Rd(..) => 28,
        Op::Wr(..) => 29,
        Op::Attr(..) => 30,
        Op::PortRd(..) => 31,
        Op::FarRd(..) => 32,
        Op::PortWr(..) => 33,
        Op::Fetched(..) => 34,
        Op::Fill(..) => 35,
        Op::Jz(..) => 36,
        Op::Jmp(..) => 37,
        Op::Exit(..) => 38,
        Op::Ret => 39,
        Op::Entry => 40,
        Op::Cross(..) => 41,
        Op::FarRd2(..) => 42,
        Op::Waits(_) => 43,
        Op::FarWr(..) => 44,
        Op::Mirrored(..) => 45,
        Op::Ask(..) => 46,
        #[cfg(feature = "copr")]
        Op::Copr(_) => 47,
    }
}

impl Safe {
    /// An executor.
    #[must_use]
    pub fn new() -> Safe {
        Safe::default()
    }
}

impl<G: Guest> Executor<G> for Safe {
    type Code = Code;

    /// It runs a block from any of its resume points; the rest is [`Caps::PLAIN`]'s.
    fn caps(&self) -> Caps {
        Caps {
            resumes: true,
            ..Caps::PLAIN
        }
    }

    fn compile(&mut self, f: &Func) -> Code {
        lower(f)
    }

    #[cfg(feature = "ops")]
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            out,
            "xlat      safe: {} operation(s) of the flat form run, {} inside a block's loop",
            self.ops, self.ops_loop
        )?;
        for (k, n) in self.ops_by.iter().enumerate() {
            if *n != 0 {
                writeln!(out, "xlat      safe op {}: {n}", OP_NAMES[k])?;
            }
        }
        Ok(())
    }

    fn run(&mut self, code: &Code, ctx: &mut Ctx<'_, G>) -> u16 {
        let n = code.nvars as usize;
        let s = &mut self.slots;
        s.clear();
        s.resize(n, 0);
        s.extend_from_slice(&code.consts);
        let mut pc = 0usize;
        let mut exit = 0u16;
        loop {
            #[cfg(feature = "ops")]
            {
                self.ops += 1;
                if self.ops_by.len() < OP_KINDS {
                    self.ops_by.resize(OP_KINDS, 0);
                }
                self.ops_by[op_kind(&code.ops[pc])] += 1;
                if code.in_loop.get(pc).copied().unwrap_or(false) {
                    self.ops_loop += 1;
                }
            }
            match code.ops[pc] {
                Op::Mov(d, a) => s[d as usize] = s[a as usize],
                Op::Bin(op, d, a, b) => s[d as usize] = crate::ir::fold_bin(op, s[a as usize], s[b as usize]),
                Op::Sext(d, a, k) => s[d as usize] = crate::ir::fold_un(Un::Sext(k), s[a as usize]),
                Op::Zext(d, a, k) => s[d as usize] = crate::ir::fold_un(Un::Zext(k), s[a as usize]),
                Op::Eqz(d, a) => s[d as usize] = i64::from(s[a as usize] == 0),
                Op::Rev16(d, a) => s[d as usize] = i64::from((s[a as usize] as u16).reverse_bits()),
                Op::Un(op, d, a) => s[d as usize] = crate::ir::fold_un(op, s[a as usize]),
                Op::Sel(d, c, a, b) => {
                    s[d as usize] = if s[c as usize] != 0 {
                        s[a as usize]
                    } else {
                        s[b as usize]
                    };
                }
                Op::Ld(d, f) => s[d as usize] = G::get(ctx.regs, ctx.frame, f),
                Op::St(f, a) => {
                    let v = s[a as usize];
                    debug_assert!(
                        G::info(f).w.bits() != 1 || v == 0 || v == 1,
                        "a flag stored as {v}: {}",
                        G::info(f).name
                    );
                    G::set(ctx.regs, ctx.frame, f, v);
                }
                Op::Rd(d, a, acc) => match unit::<G>(ctx.regs, s[a as usize], acc, false) {
                    Some(o) => s[d as usize] = crate::mem::load(ctx.mem, o, acc),
                    // the fast path missed: the access's exit, the state as the instruction found it
                    None => {
                        exit = acc.miss;
                        pc = code.epilogue as usize;
                        continue;
                    }
                },
                Op::Wr(a, v, acc) => {
                    let x = s[a as usize];
                    let Some(o) = unit::<G>(ctx.regs, x, acc, true) else {
                        exit = acc.miss;
                        pc = code.epilogue as usize;
                        continue;
                    };
                    crate::mem::store(ctx.mem, o, acc, s[v as usize]);
                    if let Some(log) = ctx.writes.as_deref_mut() {
                        log.push(written(G::MEM, x));
                    }
                }
                Op::Attr(d, p) => {
                    let len = G::ATTR.len.max(1);
                    s[d as usize] = i64::from(G::attr(ctx.frame, s[p as usize] as usize & (len - 1)));
                }
                Op::PortRd(d, ok, p, at) => {
                    let (x, a) = G::port_read(ctx.ports, s[p as usize], at);
                    s[d as usize] = x;
                    s[ok as usize] = a.code();
                }
                Op::FarRd(d, ok, w, at) => {
                    let (x, a) = G::far_read(ctx.ports, s[w as usize], at);
                    s[d as usize] = x;
                    s[ok as usize] = a.code();
                }
                Op::FarRd2(d, ok, w, at) => {
                    let (x, a) = G::far_read2(ctx.ports, s[w as usize], at);
                    s[d as usize] = x;
                    s[ok as usize] = a.code();
                }
                Op::PortWr(ok, p, v, at) => {
                    s[ok as usize] = G::port_write(ctx.ports, s[p as usize], s[v as usize], at).code();
                }
                Op::FarWr(ok, w, v, at) => {
                    s[ok as usize] = G::far_write(ctx.frame, ctx.ports, s[w as usize], s[v as usize], at).code();
                }
                Op::Fetched(d, block, tag, lines) => {
                    s[d as usize] = i64::from(G::fetched(ctx.frame, block, tag, lines));
                }
                Op::Mirrored(d, i, w) => {
                    let i = s[i as usize] as usize & (G::MIRROR.len.max(1) - 1);
                    s[d as usize] = i64::from(i64::from(G::mirror(ctx.frame, i)) == s[w as usize]);
                }
                Op::Ask(d, a, b, what) => {
                    s[d as usize] = G::ask(ctx.frame, ctx.ports, s[a as usize], s[b as usize], what);
                }
                Op::Fill(d, lo, hi, frozen) => {
                    s[d as usize] = G::fill(ctx.frame, ctx.ports, lo, hi, frozen);
                }
                Op::Waits(d) => {
                    s[d as usize] = G::waits(ctx.frame, ctx.ports);
                }
                Op::Cross(d, n, cycles) => {
                    s[d as usize] = cross_in::<G>(ctx.frame, ctx.ports, s[n as usize] as u64, cycles);
                }
                #[cfg(feature = "copr")]
                Op::Copr(i) => {
                    let k = code.coprs[i as usize];
                    let (x, y, acc) = G::copr(
                        ctx.frame,
                        ctx.ports,
                        k.op,
                        s[k.a as usize],
                        s[k.b as usize],
                        s[k.c as usize],
                    );
                    s[k.dst as usize] = x;
                    s[k.dst2 as usize] = y;
                    s[k.ok as usize] = acc.code();
                }
                Op::Jz(c, to) => {
                    if s[c as usize] == 0 {
                        pc = to as usize;
                        continue;
                    }
                }
                Op::Jmp(to) => {
                    pc = to as usize;
                    continue;
                }
                Op::Exit(site) => {
                    exit = site;
                    pc = code.epilogue as usize;
                    continue;
                }
                Op::Ret => return exit,
                Op::Entry => {
                    let e = ctx.frame.head.entry as usize;
                    if e != 0
                        && let Some(&to) = code.entries.get(e - 1)
                    {
                        pc = to as usize;
                        continue;
                    }
                }
            }
            pc += 1;
        }
    }
}
