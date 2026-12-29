// SPDX-License-Identifier: MPL-2.0

//! The TI925T's front end: ARM and Thumb instructions to the engine's IR, each as the architecture core in
//! `ngfxe-cpu-arm` (`arch/exec_arm.rs`, `arch/exec_thumb.rs`) does it. The block's shape is the ARM7TDMI's
//! ([`crate::front`]): up to [`MAX_INSNS`] instructions, on through a conditional branch and a static branch into the
//! same window, the budget checked before every instruction but the first. **Each instruction's one side exit is made
//! before anything it counts or writes**, and every guard (a TLB miss, a misaligned access, a block transfer across a
//! page, a full journal) leaves there. A branch is a write of r15, wherever it goes: a target the core cannot fetch from
//! aborts at the next instruction, the interpreter's.
//!
//! **Counts**: a step an instruction; its time in eighths of a cycle (the cycles' counter, the budget's: `Func::unit`),
//! by the ARM9TDMI's table (`ngfxe_isa_arm::arm9`, as the architecture core charges it: a failed condition one cycle,
//! a multiply's early termination computed from its operand, a load's interlock with the instructions after it, read
//! at translation in the load's 1 KiB block and kept in the block's spans) and the window's fold (its wait state
//! `ws[0]`, eighths an instruction), the fold apart in the guest's counter [`FOLDS`] too; a read or a write each data
//! access (a block transfer of `n` words is `n`); a literal read at translation is still the load's one read.
//!
//! **Left to the interpreter** (the block ends before the instruction, whatever its condition):
//!
//! - the exceptions and the coprocessor: SWI, BKPT, an undefined slot, MCR, MRC, CDP, LDC, STC;
//! - what reads or writes a PSR or the user bank: MRS, MSR, a data processing with S into r15, `LDM^`, `STM^`;
//! - the `NV` space, SWP and SWPB, the translated transfers (LDRT …), an empty register list;
//! - the forms the manual leaves UNPREDICTABLE for naming r15: a register-specified shift, a multiply, a register
//!   offset, a base written back, a block transfer's base, a byte or halfword transfer's register, a Thumb `CMP`'s
//!   first register, a Thumb `BX r15` at an address that is not a word's;
//! - its other UNPREDICTABLE or undefined forms the core runs: an ARM multiply whose result is its first operand, a long
//!   one whose results are one register, a Thumb high-register `ADD`, `CMP` or `MOV` of two low registers, a
//!   post-indexed halfword transfer with W, an immediate `TST` or `CMP` without S;
//! - what the translation finds unfit: an instruction the source refuses ([`Src::ok`]), an address known to be
//!   misaligned; a stop ([`Src::stop`]) ends the block with an [`ExitKind::Recheck`] exit.
//!
//! The core's rules are translated where the manual leaves a value UNPREDICTABLE too: a load into a base written back
//! wins, a stored base that is not the list's lowest register is the moved one (the old one for a guest whose core does
//! that, neither of the two here), and a multiply that sets the flags (compiled code's, Thumb's `MUL` among them) keeps
//! C.

mod arm;
mod shift;
mod thumb;

use alloc::vec::Vec;

use ngfxe_isa_arm::arm9;
use ngfxe_xlat::build::{Builder, ExitKind, Translated, Untranslatable, no};
use ngfxe_xlat::field::W;
use ngfxe_xlat::frame::{CYCLES, STEPS};
use ngfxe_xlat::ir::{Acc, Bin, Inst, Order, Val};

use super::guest::{
    CACHES, FC, FNZ, FNZX, FOLDS, FV, HELD, JCAP, JENTRY, JHOP, JIDX, JVA, LEAD, NF, PAGE, PSR, R, READS, THUMB,
    Ti925t, VA, WRITES,
};
use crate::cached::{LINE, Use};
use crate::front::{Block, Flow, FrontOptions, M, MAX_INSNS, Out, ResumeSite, Src, Window};

/// The builder.
type B = Builder<Ti925t, NF>;

/// The room a block needs left to follow a static branch (the ARM7TDMI's).
const FOLLOW_ROOM: u32 = 8;

/// What an instruction's translation reads.
struct At<'a> {
    src: &'a dyn Src,
    opts: &'a FrontOptions,
    /// The block's window.
    win: Window,
    /// r15 as the instruction reads it: its address + 8 (ARM), + 4 (Thumb).
    pcv: u32,
    /// The instruction's side exit.
    side: u16,
    /// Thumb.
    thumb: bool,
    /// The instructions the block holds so far, this one included.
    seen: &'a [u32],
    /// The block's room left for instructions.
    room: u32,
    /// The eighths of a cycle each instruction of the window costs beyond its cycles: the memory's fold.
    fold: i64,
    /// What the guest's core states.
    core: Core,
}

/// What a guest's core states of its blocks.
#[derive(Clone, Copy, Default)]
struct Core {
    /// `MRS` and `MSR` of the CPSR translated, N and Z both set held ([`make_status`]).
    status: bool,
    /// The core stores a base it writes back as it stood (its variant's `STORES_OLD_BASE` in `ngfxe-cpu-arm`).
    old_base: bool,
    /// Each access waits for the memory as the caches say ([`make_cached`]).
    cached: bool,
}

/// What an instruction still waits for, of a core with caches: the line it comes from, where the one before it came from
/// another, by its address; its data, by kind, first address and words.
#[derive(Clone, Copy, Default)]
struct Due {
    line: Option<u32>,
    data: Option<(Use, Val, u32)>,
}

/// One instruction's translation.
struct Ix<'a, 'b> {
    b: &'b mut B,
    at: &'b At<'a>,
    out: &'b mut Out,
    due: &'b mut Due,
}

impl Ix<'_, '_> {
    // ---- values --------------------------------------------------------------------------------------------------

    /// Register `i`'s value as the instruction found it, 32 bits; r15 is the instruction's address + 8 (+ 4 in Thumb).
    fn reg(&mut self, i: usize) -> Val {
        if i == 15 {
            return c32(self.at.pcv);
        }
        let v = self.b.ld(R[i]);
        self.b.copy(v)
    }

    /// Register `i` (not r15) takes `v`'s low 32 bits.
    fn set(&mut self, i: usize, v: Val) {
        let v = self.m32(v);
        self.b.st(R[i], v);
    }

    /// `v`'s low 32 bits.
    fn m32(&mut self, v: Val) -> Val {
        self.b.and(v, Val::C(M))
    }

    /// `a + b`, 32 bits.
    fn add32(&mut self, a: Val, b: Val) -> Val {
        let s = self.b.add(a, b);
        self.m32(s)
    }

    /// Bit 31 of `v` (0 or 1).
    fn bit31(&mut self, v: Val) -> Val {
        let s = self.b.shru(v, 31);
        self.b.and(s, Val::C(1))
    }

    // ---- the flags -----------------------------------------------------------------------------------------------

    /// N and Z from the 32-bit result `d` (kept as it: N its bit 31, Z its being 0), C and V as they were.
    fn nz(&mut self, d: Val) {
        if self.at.core.status {
            self.b.st(FNZX, d);
            self.out.result = true;
        } else {
            self.b.st(FNZ, d);
        }
    }

    /// N and Z, C, V (0 or 1 each) as the instruction found them, in the TI915T's blocks.
    fn flags_x(&mut self) -> [Val; 4] {
        let b = &mut *self.b;
        let (nz, cf, v) = (b.ld(FNZX), b.ld(FC), b.ld(FV));
        let (nz, cf, v) = (b.copy(nz), b.copy(cf), b.copy(v));
        let n = b.shru(nz, 31);
        let (n, z) = if self.out.result {
            (n, b.eqz(nz))
        } else {
            // 0, or past every 32-bit result ([`super::guest::NZ_BOTH`]): 64 bits, unsigned
            let n = b.and(n, Val::C(1));
            let less = b.sub(nz, Val::C(1));
            (n, b.geu(less, Val::C(i64::from(u32::MAX))))
        };
        [n, z, cf, v]
    }

    /// A logical operation's flags: N and Z from `d`, C the shifter's carry out where it has one, V as it was.
    fn logic_flags(&mut self, d: Val, carry: Option<Val>) {
        self.nz(d);
        if let Some(c) = carry {
            self.b.st(FC, c);
        }
    }

    /// The flags of `d`, the low 32 bits of `wide` = `m` + `n` (+ C): C the sum's bit 32; V the operands of one sign,
    /// the sum of the other.
    fn add_flags(&mut self, m: Val, n: Val, wide: Val, d: Val) {
        self.nz(d);
        let c = self.b.shru(wide, 32);
        self.b.st(FC, c);
        let md = self.b.xor(m, d);
        let nd = self.b.xor(n, d);
        let both = self.b.and(md, nd);
        let v = self.bit31(both);
        self.b.st(FV, v);
    }

    /// The flags of `d`, the 32-bit `m` − `n` − `borrow`: C no borrow out; V the operands' signs differ and the
    /// difference's is not `m`'s.
    fn sub_flags(&mut self, m: Val, n: Val, borrow: Val, d: Val) {
        self.nz(d);
        let nb = self.b.add(n, borrow);
        let c = self.b.geu(m, nb);
        self.b.st(FC, c);
        let mn = self.b.xor(m, n);
        let md = self.b.xor(m, d);
        let both = self.b.and(mn, md);
        let v = self.bit31(both);
        self.b.st(FV, v);
    }

    /// C as the instruction found it (0 or 1).
    fn cflag(&mut self) -> Val {
        let c = self.b.ld(FC);
        self.b.copy(c)
    }

    /// 1 less C as the instruction found it: what `SBC` and `RSC` take off.
    fn borrow(&mut self) -> Val {
        let c = self.cflag();
        self.b.sub(Val::C(1), c)
    }

    /// Whether condition `c` passes (0 or 1; `AL` a constant 1).
    fn cond(&mut self, c: u32) -> Val {
        if c & 0xF == 0xE {
            return Val::C(1);
        }
        let [n, z, cf, v] = if self.at.core.status {
            self.flags_x()
        } else {
            let b = &mut *self.b;
            let (nz, cf, v) = (b.ld(FNZ), b.ld(FC), b.ld(FV));
            let (nz, cf, v) = (b.copy(nz), b.copy(cf), b.copy(v));
            let n = b.shru(nz, 31);
            [n, b.eqz(nz), cf, v]
        };
        let b = &mut *self.b;
        match c & 0xF {
            0 => z,
            1 => b.eqz(z),
            2 => cf,
            3 => b.eqz(cf),
            4 => n,
            5 => b.eqz(n),
            6 => v,
            7 => b.eqz(v),
            8 => {
                let nz = b.eqz(z);
                b.and(cf, nz)
            }
            9 => {
                let nc = b.eqz(cf);
                b.or(nc, z)
            }
            10 => b.eq(n, v),
            11 => b.ne(n, v),
            12 => {
                let nz = b.eqz(z);
                let ge = b.eq(n, v);
                b.and(nz, ge)
            }
            13 => {
                let lt = b.ne(n, v);
                b.or(z, lt)
            }
            _ => Val::C(0),
        }
    }

    // ---- the guards and the memory -------------------------------------------------------------------------------

    /// Leaves at the instruction's side exit where `bad` is not 0.
    fn guard_bad(&mut self, bad: Val) -> Translated<()> {
        match bad {
            Val::C(0) => Ok(()),
            Val::C(_) => Err(no("a guard that always fails")),
            Val::V(_) => {
                let side = self.at.side;
                self.b.if_(bad, |b| b.emit(Inst::Exit(side)), |_| {});
                Ok(())
            }
        }
    }

    /// The access `w` wide, little-endian, leaving at the side exit on a miss (a misaligned one misses).
    fn acc(&self, w: W) -> Acc {
        Acc::new(w, Order::Le, self.at.side)
    }

    /// The access's address noted for the dispatcher. One the translation knows is misaligned would miss every time, so
    /// the instruction is the interpreter's.
    fn touch(&mut self, a: Val, w: W) -> Translated<()> {
        if let Val::C(a) = a
            && a & (i64::from(w.bytes()) - 1) != 0
        {
            return Err(no("an address known to be misaligned"));
        }
        self.b.st(VA, a);
        Ok(())
    }

    /// The `n` units from `first` on, read in order, each as it was read.
    fn load(&mut self, first: Val, w: W, n: u32) -> Translated<Vec<Val>> {
        self.touch(first, w)?;
        let acc = self.acc(w);
        let mut got = Vec::new();
        for k in 0..n {
            let a = self.add32(first, c32(k * w.bytes()));
            got.push(self.b.read(a, acc));
        }
        self.due_data(Use::Load, first, n);
        Ok(got)
    }

    /// The value at `a`, `w` wide: asked of the run's devices where the source says so ([`Src::far`]).
    fn load1(&mut self, a: Val, w: W) -> Translated<Val> {
        let pc = self.at.pcv.wrapping_sub(if self.at.thumb { 4 } else { 8 });
        if self.at.core.status && !self.at.core.cached && w == W::B32 && self.at.src.far(pc) {
            return self.far(a);
        }
        let got = self.load(a, w, 1)?;
        Ok(got[0])
    }

    /// The word at `a` of the run's devices ([`crate::ti915t::Ports::word`]), leaving at the side exit where they refuse:
    /// nothing of the instruction is counted or written yet.
    fn far(&mut self, a: Val) -> Translated<Val> {
        self.touch(a, W::B32)?;
        let now = self.b.cycles_now();
        let now = self.b.shl(now, 32);
        let word = self.b.or(now, a);
        let (dst, ok) = (self.b.var(), self.b.var());
        let at = self.at.pcv;
        self.b.emit(Inst::FarRead2 { dst, ok, word, at });
        let bad = self.b.eqz(Val::V(ok));
        self.guard_bad(bad)?;
        Ok(Val::V(dst))
    }

    /// Writes `vals` from `first` on, in order. In a journaled block, and in a lead run ([`LEAD`] not 0), every old value
    /// is read and its entry written ahead of the first store, and the index moved after the last, so that a miss
    /// anywhere leaves with the memory and the journal as the instruction found them (a transfer's words lie in one
    /// page: where the first hits, all do). A lead run of the TI915T's alone moves it ahead of them
    /// ([`Ix::lead_entries`]).
    fn store(&mut self, first: Val, vals: &[Val], w: W) -> Translated<()> {
        self.touch(first, w)?;
        let n = vals.len() as u32;
        let acc = self.acc(w);
        let at: Vec<Val> = (0..n).map(|k| self.add32(first, c32(k * w.bytes()))).collect();
        let journal = self.at.opts.journal;
        if journal {
            self.journal_room(n)?;
            for (k, &a) in at.iter().enumerate() {
                let old = self.b.read(a, acc);
                let entry = [a, old, c32(w.bytes())];
                self.journal(k as u32, &entry);
            }
        }
        // a lead run's: the switch read at run time, the room checked first
        let lead = if journal {
            None
        } else if self.at.core.status {
            self.lead_entries(&at, w);
            None
        } else {
            let lead = self.b.ld(LEAD);
            let on = self.b.bin(Bin::Ne, lead, Val::C(0));
            let j = self.b.ld(JIDX);
            let end = self.b.add(j, c32(n));
            let over = self.b.bin(Bin::GtU, end, c32(JCAP));
            let bad = self.b.and(over, on);
            self.guard_bad(bad)?;
            let to = (JVA, self.acc(W::B32));
            let bytes = c32(w.bytes());
            self.b.if_(
                on,
                |b| {
                    for (k, &a) in at.iter().enumerate() {
                        let old = b.read(a, acc);
                        journal_in(b, to, k as u32, &[a, old, bytes]);
                    }
                },
                |_| {},
            );
            Some(on)
        };
        for (&a, &v) in at.iter().zip(vals) {
            self.b.write(a, v, acc);
        }
        self.due_data(Use::Store, first, n);
        match lead {
            None if !journal => {}
            None => self.journal_done(n),
            Some(on) => {
                let j = self.b.ld(JIDX);
                let by = self.b.mul(on, c32(n));
                let j = self.b.add(j, by);
                self.b.st(JIDX, j);
            }
        }
        Ok(())
    }

    /// The TI915T's entries of a lead run for the stores at `at`, with one test outside such a run: the index is past them
    /// before the stores, so a store that misses where its read hit (a page that reads alone) leaves entries of writes
    /// not made, which the node knows by that page. The entries go to the arena's end itself (`Acc::miss` 0): the
    /// journal's pages take no place of the soft TLB from the phone's.
    fn lead_entries(&mut self, at: &[Val], w: W) {
        let (side, acc) = (self.at.side, self.acc(w));
        let lead = self.b.ld(LEAD);
        let on = self.b.bin(Bin::Ne, lead, Val::C(0));
        self.b.if_(
            on,
            |b| {
                let j = b.ld(JIDX);
                let end = b.add(j, c32(at.len() as u32));
                let over = b.bin(Bin::GtU, end, c32(JCAP));
                b.if_(over, |b| b.emit(Inst::Exit(side)), |_| {});
                for (k, &a) in at.iter().enumerate() {
                    let old = b.read(a, acc);
                    let to = (JOWN, Acc::new(W::B32, Order::Le, 0));
                    journal_in(b, to, k as u32, &[a, old, c32(w.bytes())]);
                }
                b.st(JIDX, end);
            },
            |_| {},
        );
    }

    /// The words from `first` on, `n` of them, lie in one page, else the side exit.
    fn one_page(&mut self, first: Val, n: u32) -> Translated<()> {
        let size = 1i64 << PAGE;
        let off = self.b.and(first, Val::C(size - 1));
        let end = self.b.add(off, c32(4 * n));
        let bad = self.b.bin(Bin::GtU, end, Val::C(size));
        self.guard_bad(bad)
    }

    // ---- the journal ---------------------------------------------------------------------------------------------

    /// Leaves at the side exit where the journal has no room for `n` more entries ([`JCAP`]).
    fn journal_room(&mut self, n: u32) -> Translated<()> {
        let j = self.b.ld(JIDX);
        let end = self.b.add(j, c32(n));
        let bad = self.b.bin(Bin::GtU, end, c32(JCAP));
        self.guard_bad(bad)
    }

    /// Writes `words` from entry `k` past the journal's index on, little-endian; the index is not moved.
    fn journal(&mut self, k: u32, words: &[Val]) {
        let to = (JVA, self.acc(W::B32));
        journal_in(self.b, to, k, words);
    }

    /// The journal's index past the `n` entries written.
    fn journal_done(&mut self, n: u32) {
        let j = self.b.ld(JIDX);
        let j = self.b.add(j, c32(n));
        self.b.st(JIDX, j);
    }

    /// The hop's record at a journaled block's top ([`JHOP`]; the two shifter words 0, its eighths so far in words 21
    /// and 22, low and high); with no room the block leaves at its first side exit.
    fn hop_record(&mut self, key: u32) -> Translated<()> {
        self.journal_room(JHOP)?;
        let steps = self.b.steps_now();
        let mut words = alloc::vec![c32(key), steps, Val::C(0), Val::C(0)];
        words.extend((0..15).map(|i| self.reg(i)));
        let nz = self.b.ld(if self.at.core.status { FNZX } else { FNZ });
        let c = self.b.ld(FC);
        let v = self.b.ld(FV);
        let v = self.b.shl(v, 1);
        let mut cv = self.b.or(c, v);
        let (mut nz, mut psr) = (nz, Val::C(0));
        if self.at.core.status {
            // bit 2: N and Z both set
            let both = self.b.shru(nz, 32);
            let both = self.b.shl(both, 2);
            cv = self.b.or(cv, both);
            nz = self.m32(nz);
            psr = self.b.ld(PSR);
        }
        let units = self.b.cycles_now();
        let lo = self.m32(units);
        let hi = self.b.shru(units, 32);
        words.extend([nz, cv, lo, hi, psr]);
        self.journal(0, &words);
        self.journal_done(JHOP);
        Ok(())
    }

    // ---- the waits -----------------------------------------------------------------------------------------------

    /// The instruction waits for the `n` units from `first` on, of a core with caches.
    fn due_data(&mut self, what: Use, first: Val, n: u32) {
        if self.at.core.cached {
            self.due.data = Some((what, first, n));
        }
    }

    /// The waits still due: the line's, then the data's. Past the instruction's guards alone, as nothing may leave at its
    /// side exit once a wait is taken.
    fn waits(&mut self) {
        let due = core::mem::take(self.due);
        if let Some(pc) = due.line {
            wait_in(self.b, Use::Fetch, c32(pc), 1);
        }
        if let Some((what, first, n)) = due.data {
            wait_in(self.b, what, first, n);
        }
    }

    // ---- the flow ------------------------------------------------------------------------------------------------

    /// The eighths of an instruction of `cycles` cycles: its cycles and the window's fold.
    fn units(&self, cycles: u32) -> i64 {
        i64::from(cycles * arm9::UNITS) + self.at.fold
    }

    /// The instruction's step, its `units` eighths (its fold among them) and its data reads and writes.
    fn count(&mut self, reads: u32, writes: u32, units: i64) {
        count_in(self.b, units, self.at.fold, reads);
        self.b.count(WRITES, i64::from(writes));
    }

    /// A multiply's early termination by its operand `rs` (`arm9::multiplier` in the block's terms) as eighths of a
    /// cycle; the caller counts it where the multiply runs.
    fn multiplier(&mut self, rs: Val, signed: bool) -> Val {
        let b = &mut *self.b;
        let mut m = Val::C(i64::from(arm9::UNITS));
        for k in [8, 16, 24] {
            let top = b.shru(rs, k);
            let zero = b.eqz(top);
            let early = if signed {
                let ones = b.eq(top, Val::C(i64::from(u32::MAX >> k)));
                b.or(zero, ones)
            } else {
                zero
            };
            let more = b.eqz(early);
            let eighths = b.mul(more, Val::C(i64::from(arm9::UNITS)));
            m = b.add(m, eighths);
        }
        m
    }

    /// The interlock cycles load `l` (the instruction translated now, at `pc`) costs before the instructions after it,
    /// read at translation in its 1 KiB block (`arm9::interlock`), their bytes kept in the block's spans. The load is
    /// the interpreter's where the source cannot read one the core would.
    fn interlock(&mut self, l: Option<arm9::Load>) -> Translated<u32> {
        let Some(l) = l else { return Ok(0) };
        let w = if self.at.thumb { 2 } else { 4 };
        let pc = self.at.pcv.wrapping_sub(2 * w);
        let Some(next) = self.uses_at(pc, pc.wrapping_add(w))? else {
            return Ok(0);
        };
        let then = if arm9::reads_then(l, next) {
            self.uses_at(pc, pc.wrapping_add(2 * w))?
        } else {
            None
        };
        Ok(arm9::interlock(l, next, then))
    }

    /// What the instruction at `a` asks of the registers before it, read at translation: `None` outside `pc`'s 1 KiB
    /// block, where the core reads nothing. Its word must be plain memory the source holds ([`Src::literal`]); whether
    /// it may be translated itself does not matter.
    fn uses_at(&mut self, pc: u32, a: u32) -> Translated<Option<arm9::Uses>> {
        if !arm9::same_block(pc, a) {
            return Ok(None);
        }
        let w = if self.at.thumb { 2 } else { 4 };
        if !self.at.win.holds(a, w) || self.at.src.literal(a & !3).is_none() {
            return Err(no("an instruction after a load the source does not hold"));
        }
        self.out.literals.push(a & !3);
        Ok(Some(if self.at.thumb {
            let op = self.at.src.code16(a);
            arm9::thumb_uses(op, ngfxe_isa_arm::ThumbClass::of_opcode(op))
        } else {
            let op = self.at.src.code32(a);
            arm9::arm_uses(op, ngfxe_isa_arm::ArmClass::of_opcode(op))
        }))
    }

    /// Whether the block follows a static branch to `to` in its own state (counting the branch if so): the target is in
    /// the block's window, translatable, no stop and not already in the block (a back edge is linked), and the block
    /// has room.
    fn follow(&mut self, to: u32, call: bool) -> Option<Flow> {
        let at = self.at;
        let width = if at.thumb { 2 } else { 4 };
        if at.opts.follow < if call { 2 } else { 1 }
            || (at.opts.split && at.src.entry(to, at.thumb))
            || !at.win.holds(to, width)
            || at.room < FOLLOW_ROOM
            || at.seen.contains(&to)
            || !at.src.ok(to)
            || at.src.stop(to, at.thumb)
        {
            return None;
        }
        let units = self.units(3);
        self.count(0, 0, units);
        Some(Flow::Jump(to))
    }

    /// How a static exit to `to` in state `thumb` leaves: [`ExitKind::Recheck`] at a stop, else [`ExitKind::End`].
    fn exit_kind(&self, to: u32, thumb: bool) -> ExitKind {
        if self.at.src.stop(to, thumb) {
            ExitKind::Recheck
        } else {
            ExitKind::End
        }
    }

    /// Ends the block at the static target `to` in state `thumb`, the instruction counted with its `reads` and its
    /// `cycles`.
    fn exit_static(&mut self, to: u32, thumb: bool, reads: u32, cycles: u32) {
        let kind = self.exit_kind(to, thumb);
        let (units, fold) = (self.units(cycles), self.at.fold);
        let site = self.b.exit_with(kind, c32(to), |b| count_in(b, units, fold, reads));
        if thumb != self.at.thumb {
            self.out.flips.push(site);
        }
    }

    /// Where `p` holds, the block ends at the static target `to` in the instruction's state (a branch taken: three
    /// cycles), `link` written to r14 there where given; otherwise it goes on.
    fn exit_static_if(&mut self, p: Val, to: u32, link: Option<u32>) {
        let kind = self.exit_kind(to, self.at.thumb);
        let (units, fold) = (self.units(3), self.at.fold);
        self.b.if_(
            p,
            |b| {
                b.exit_with(kind, c32(to), |b| {
                    if let Some(lr) = link {
                        b.st(R[14], c32(lr));
                    }
                    count_in(b, units, fold, 0);
                });
            },
            |_| {},
        );
    }

    /// Ends the block at the target `to` in state `t` (0 or 1), the instruction counted with its `reads` and its
    /// `cycles`: a computed one's pc and state go to the register file ([`Block::dyns`]), a known one is a static exit.
    fn leave(&mut self, to: Val, t: Val, reads: u32, cycles: u32) {
        if let (Val::C(to), Val::C(t)) = (to, t) {
            self.exit_static(to as u32, t != 0, reads, cycles);
            return;
        }
        let (units, fold) = (self.units(cycles), self.at.fold);
        let site = self.b.exit_with(ExitKind::End, to, |b| {
            count_in(b, units, fold, reads);
            b.st(THUMB, t);
        });
        self.out.dyns.push(site);
    }

    /// `BX` to the value `t`: Thumb with bit 0 (its bit 0 dropped), else ARM (its low two bits dropped).
    fn bx(&mut self, t: Val) {
        let tb = self.b.and(t, Val::C(1));
        let a16 = self.b.and(t, Val::C(0xFFFF_FFFE));
        let a32 = self.b.and(t, Val::C(0xFFFF_FFFC));
        let to = self.b.select(tb, a16, a32);
        self.leave(to, tb, 0, 3);
    }
}

/// The journal's place as an offset in the run's memory: 64 KiB from its end, whatever its size ([`JVA`]'s pages lie
/// there).
const JOWN: u32 = 0xFFFF_0000;

/// Writes `words` from entry `k` past the journal's index on, little-endian, the index not moved: the lockstep's journal
/// and a lead run's alike, each at its base with its access.
fn journal_in(b: &mut B, (base, acc): (u32, Acc), k: u32, words: &[Val]) {
    let j = b.ld(JIDX);
    let e = b.mul(j, c32(JENTRY));
    let e = b.add(e, c32(base + k * JENTRY));
    for (i, &v) in words.iter().enumerate() {
        let a = b.add(e, c32(4 * i as u32));
        b.write(a, v, acc);
    }
}

/// An instruction counted where the code stands: a step, its `units` eighths, its `fold` in the census's counter, its
/// `reads`.
fn count_in(b: &mut B, units: i64, fold: i64, reads: u32) {
    b.count(STEPS, 1);
    b.count(CYCLES, units);
    b.count(FOLDS, fold);
    b.count(READS, i64::from(reads));
}

/// The `n` words from `first` on wait as the accesses `what` where the code stands ([`crate::cached`]): nothing where the
/// words of what is ready name every line of theirs, else what the model answers, in the time and in the census's fold.
fn wait_in(b: &mut B, what: Use, first: Val, n: u32) {
    let mut ready: Option<Val> = None;
    // the first word, one in each line after it, the last
    let mut k = 0;
    loop {
        let a = if k == 0 {
            first
        } else {
            let a = b.add(first, c32(4 * k));
            b.and(a, Val::C(M))
        };
        let line = b.shru(a, i64::from(LINE.trailing_zeros()));
        let at = b.and(line, c32(what.sets() - 1));
        let at = b.add(at, c32(what.first()));
        let r = b.mirrored(at, line);
        ready = Some(match ready {
            Some(all) => b.and(all, r),
            None => r,
        });
        if k + 1 >= n {
            break;
        }
        k = (k + LINE / 4).min(n - 1);
    }
    let Some(ready) = ready else { return };
    let not = b.eqz(ready);
    b.if_(
        not,
        |b| {
            let now = b.cycles_now();
            let stall = b.ask(what.ask(n), first, now);
            b.count_val(CYCLES, stall);
            b.count_val(FOLDS, stall);
        },
        |_| {},
    );
}

/// The constant `v`.
fn c32(v: u32) -> Val {
    Val::C(i64::from(v))
}

/// The block at `pc` in state `thumb`, made as `opts` says.
///
/// # Errors
///
/// Where no instruction of it translates: why the first is the interpreter's.
pub fn make_with(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
    make(src, pc, thumb, opts, Core::default())
}

/// [`make_with`] for the TI915T ([`crate::ti915t`]): `MRS` and `MSR` of the CPSR in the mode as it is and the cache
/// operations translated too, N and Z both set held ([`FNZX`]), and a lead run's journal of its own form.
///
/// # Errors
///
/// As [`make_with`]'s.
pub fn make_status(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
    let core = Core {
        status: true,
        ..Core::default()
    };
    make(src, pc, thumb, opts, core)
}

/// [`make_status`] for a TI925T with its caches' time ([`crate::cached`]): each instruction that comes from another line
/// than the one before it, each data access and each cache operation wait as the caches say, and a block store stores the
/// old base. The block's resume points are the instructions that ask for their line.
///
/// # Errors
///
/// As [`make_with`]'s.
pub fn make_cached(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
    let core = Core {
        status: true,
        old_base: true,
        cached: true,
    };
    make(src, pc, thumb, opts, core)
}

/// The block, by what the guest's core states.
fn make(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions, core: Core) -> Result<Block, &'static str> {
    let win = src.window(pc).ok_or("no executable window")?;
    let width = if thumb { 2 } else { 4 };
    let mut b = B::new(&[]);
    b.clean = opts.clean;
    b.widths = opts.widths;
    let mut out = Out::default();
    // the instruction's pc, and past the last one the block holds
    let mut x = pc;
    let mut end = pc;
    let mut n = 0u32;
    let mut ended = false;
    let mut why = "the block's longest";
    // the segments left behind at a followed branch, and the one the block is in
    let mut segs: Vec<(u32, u32)> = Vec::new();
    let mut seg = pc;
    let mut seen: Vec<u32> = Vec::new();
    // the resume points marked: each one's index among the builder's marks and its instruction's pc
    let mut points: Vec<(usize, u32)> = Vec::new();
    // the line the last instruction came from, of a core with caches
    let mut line = None;
    while n < MAX_INSNS {
        if !win.holds(x, width) {
            why = "the window's end";
            break;
        }
        if !src.ok(x) {
            why = "an instruction the source refuses";
            break;
        }
        if n > 0 && src.stop(x, thumb) {
            // a stop: the block and the run end before it
            b.exit_with(ExitKind::Recheck, c32(x), |_| {});
            ended = true;
            why = "a stop";
            break;
        }
        if n > 0 && opts.split && src.entry(x, thumb) {
            // another block's entry: a chain point
            b.exit_with(ExitKind::End, c32(x), |_| {});
            ended = true;
            why = "another block's entry";
            break;
        }
        let asks = core.cached && line != Some(x / LINE);
        let resumes = opts.resumes && (asks || !core.cached);
        if resumes && n > 0 {
            // a resume point: the code from here assumes nothing from the code before it
            b.forget_all();
            out.result = false;
            if let Some(k) = b.resume_point() {
                points.push((k, x));
            }
        }
        let cp = b.checkpoint();
        let mark = (out.literals.len(), out.flips.len(), out.dyns.len());
        let result = out.result;
        if n > 0 {
            // no budget for this instruction (it would start at or past the bound): the block ends before it
            let s = b.cycles_now();
            let budget = Val::V(b.budget);
            let over = b.geu(s, budget);
            b.if_(
                over,
                |b| {
                    b.exit_with(ExitKind::Recheck, c32(x), |_| {});
                },
                |_| {},
            );
        }
        let side = b.side_site(x);
        seen.push(x);
        let at = At {
            src,
            opts,
            win,
            pcv: x.wrapping_add(2 * width),
            side,
            thumb,
            seen: &seen,
            room: MAX_INSNS - n,
            fold: i64::from(win.ws[0]),
            core,
        };
        let mut due = Due {
            line: asks.then_some(x),
            data: None,
        };
        let mut ix = Ix {
            b: &mut b,
            at: &at,
            out: &mut out,
            due: &mut due,
        };
        // the hop's record at a journaled block's top and at each resume point
        let hop = if opts.journal && (n == 0 || resumes) {
            ix.hop_record(crate::dispatch::key(x, thumb))
        } else {
            Ok(())
        };
        let r = hop.and_then(|()| {
            if thumb {
                thumb::insn(&mut ix, src.code16(x))
            } else {
                arm::insn(&mut ix, src.code32(x))
            }
        });
        debug_assert!(
            r.is_err() || (due.line.is_none() && due.data.is_none()),
            "a wait left out"
        );
        // an operation on the instruction cache may have taken the line
        line = (!core::mem::take(&mut out.refetch)).then_some(x / LINE);
        match r {
            Ok(Flow::Next) => {
                n += 1;
                x = x.wrapping_add(width);
                end = x;
            }
            Ok(Flow::Ended) => {
                n += 1;
                end = x.wrapping_add(width);
                ended = true;
                why = "a branch";
                break;
            }
            Ok(Flow::Jump(to)) => {
                n += 1;
                segs.push((seg, x.wrapping_add(width)));
                seg = to;
                x = to;
                end = to;
            }
            Err(Untranslatable(w)) => {
                b.rollback(&cp);
                // no point where the block now ends: nothing of it would run from there
                if points.last().is_some_and(|p| p.1 == x) {
                    points.pop();
                }
                out.literals.truncate(mark.0);
                out.flips.truncate(mark.1);
                out.dyns.truncate(mark.2);
                out.result = result;
                why = w;
                break;
            }
        }
    }
    if n == 0 {
        return Err(why);
    }
    if !ended {
        b.exit_with(ExitKind::End, c32(x), |_| {});
    }
    let mut fin = b.finish(&[]);
    // the budget counts the time, as the interpreter's limit does
    fin.func.unit = CYCLES as u8;
    // the points the builder kept (no value of the code before one used after it), as entries in order
    let resumes: Vec<ResumeSite> = fin
        .resumes
        .iter()
        .enumerate()
        .filter_map(|(e, (k, m))| {
            let &(_, pc) = points.iter().find(|p| p.0 == *k)?;
            Some(ResumeSite {
                pc,
                entry: u16::try_from(e + 1).ok()?,
                counts: m.counts,
            })
        })
        .collect();
    let mut func = fin.func;
    // the chain points: the ends whose target is known or written to the register file
    func.chains = fin
        .exits
        .iter()
        .enumerate()
        .filter_map(|(i, e)| Some((u16::try_from(i).ok()?, e)))
        .filter(|(i, e)| e.kind == ExitKind::End && (e.pc.is_some() || out.dyns.contains(i)))
        .map(|(i, _)| i)
        .collect();
    segs.push((seg, end.max(seg)));
    let mut spans: Vec<(u32, u32)> = segs.into_iter().filter(|s| s.1 > s.0).collect();
    spans.extend(out.literals.iter().map(|&a| (a, a.wrapping_add(4))));
    Ok(Block {
        func,
        exits: fin.exits,
        pc,
        thumb,
        len: n,
        spans,
        flips: out.flips,
        dyns: out.dyns,
        why,
        resumes,
    })
}

#[cfg(test)]
mod tests;
