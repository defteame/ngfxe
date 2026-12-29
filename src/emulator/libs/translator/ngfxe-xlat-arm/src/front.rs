// SPDX-License-Identifier: MPL-2.0

//! The front end: ARM and Thumb instructions to the engine's IR, each as mGBA's handler in `ngfxe-cpu-arm`
//! (`exec_arm.rs`, `exec_thumb.rs`) does it, with the CPSR's bits 27–24 taken as 0 (a dispatcher's entry check).
//! **Each instruction's side exit is made before anything it counts or writes**, and every guard (a TLB miss, a
//! computed target outside the executable windows, a block transfer across a page, a full journal) leaves there.
//!
//! A block runs up to [`MAX_INSNS`] instructions, on through a conditional branch (its taken way an exit) and through a
//! static branch into the same window unless the target is already in the block (a loop's back edge is an exit). Every
//! instruction but the first checks the budget first. A computed exit (`BX`, `POP {pc}`, `MOV pc`, `LDR pc`,
//! `ADD pc, …`) writes the next pc and state to the register file ([`Block::dyns`]).
//!
//! **Left to the interpreter** (the block ends before the instruction):
//! an exception (SWI, BKPT, an undefined or coprocessor slot, ARM's `NV` space); a write of the CPSR or an SPSR (MSR,
//! an S data processing into R15, LDM^/STM^); MRS; SWP; the translated transfers (LDRT …); a multiply that sets flags
//! or taints the tripwire's C (Thumb `MUL`, `MULS`); every form the tripwire can hit (`Tripwire::arm`'s list: an R15
//! base written back, a stored R15, a block transfer off R15, a multiply naming R15); a halfword or byte load into R15;
//! an empty register list; an instruction the poll detector has not seen or a panic landmark sits on ([`Src::ok`]); a
//! static branch to no executable window; a stop ([`Src::stop`]; a static branch there ends the block and the run
//! with an [`ExitKind::Recheck`] exit, never a link). At run time a misaligned access, a device's page, a written code
//! page or an unmapped page leaves at the instruction's side exit.

pub mod arm;
mod shift;
pub mod thumb;

use alloc::vec::Vec;

use ngfxe_xlat::build::{Builder, ExitKind, ExitSite, Translated, Untranslatable, no};
use ngfxe_xlat::field::W;
use ngfxe_xlat::frame::{CYCLES, STEPS};
use ngfxe_xlat::ir::{Acc, Bin, Func, Inst, Order, Val};

use crate::guest::{ARM_N, Arm7, FC, FNZ, FV, JCAP, JENTRY, JHOP, JIDX, JVA, NF, R, SCO, SO, THUMB, THUMB_N, VA};

/// The builder.
pub type B = Builder<Arm7, NF>;

/// The most instructions a block holds.
pub const MAX_INSNS: u32 = 64;

/// The room a block needs left to follow a static branch.
const FOLLOW_ROOM: u32 = 8;

/// A 32-bit mask.
pub(crate) const M: i64 = 0xFFFF_FFFF;

/// An executable window: addresses `[base, end)` and the region's wait states (`seq16`, `nonseq16`, `seq32`,
/// `nonseq32`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// The first address.
    pub base: u32,
    /// Past the last.
    pub end: u32,
    /// The wait states.
    pub ws: [u8; 4],
}

impl Window {
    /// Whether `[a, a + n)` lies inside it.
    #[must_use]
    pub fn holds(&self, a: u32, n: u32) -> bool {
        a >= self.base && u64::from(a) + u64::from(n) <= u64::from(self.end)
    }
}

/// A window's cycle charges (mGBA's `active*Cycles*`, as `ngfxe-cpu-arm`'s `WaitStates` precomputes them): a
/// prefetch's `1 + S`, a data access's `N − S`, a refill's `2 + N + S`, each in both widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waits {
    /// Thumb's prefetch.
    pub p16: i64,
    /// ARM's prefetch.
    pub p32: i64,
    /// A Thumb instruction's data access.
    pub d16: i64,
    /// An ARM instruction's data access.
    pub d32: i64,
    /// A refill into Thumb.
    pub r16: i64,
    /// A refill into ARM.
    pub r32: i64,
}

impl Waits {
    /// Window `w`'s.
    #[must_use]
    pub fn of(w: &Window) -> Waits {
        let [s16, n16, s32, n32] = w.ws.map(i64::from);
        Waits {
            p16: 1 + s16,
            p32: 1 + s32,
            d16: n16 - s16,
            d32: n32 - s32,
            r16: 2 + n16 + s16,
            r32: 2 + n32 + s32,
        }
    }
}

/// What the front end reads of the machine at translation.
pub trait Src {
    /// The ARM instruction word at `pc` (the core's byte order).
    fn code32(&self, pc: u32) -> u32;
    /// The Thumb halfword at `pc`.
    fn code16(&self, pc: u32) -> u16;
    /// The executable window holding `pc` (plain arena memory the core may fetch from).
    fn window(&self, pc: u32) -> Option<Window>;
    /// Every executable window a computed target may land in (at most a few).
    fn windows(&self) -> Vec<Window>;
    /// Whether the instruction at `pc` may be translated: the poll detector has seen it, no landmark sits there.
    fn ok(&self, pc: u32) -> bool;
    /// Whether (`pc`, `thumb`) is a stop: a waiting loop's head the interpreter must meet at a step's top, so no block
    /// runs into or through it. None by default.
    fn stop(&self, pc: u32, thumb: bool) -> bool {
        let _ = (pc, thumb);
        false
    }
    /// Whether (`pc`, `thumb`) is another block's entry ([`FrontOptions::split`]). None by default.
    fn entry(&self, pc: u32, thumb: bool) -> bool {
        let _ = (pc, thumb);
        false
    }
    /// Whether a later session finds the code at `pc` there again: flash, but not memory a program is loaded into. A block
    /// of other code is kept on no list ([`crate::dispatch::listed`]). So by default.
    fn lasts(&self, pc: u32) -> bool {
        let _ = pc;
        true
    }
    /// Whether the word the instruction at `pc` loads is asked of the run's devices ([`crate::ti915t::Ports`]) and not
    /// looked for in the TLB. None by default; only the TI915T's blocks ask.
    fn far(&self, pc: u32) -> bool {
        let _ = pc;
        false
    }
    /// A word of code memory read at translation (a PC-relative literal in the code's window): `None` where it is not
    /// plain memory that changes only with the code.
    fn literal(&self, a: u32) -> Option<u32>;
}

/// A block (the engine's [`ngfxe_xlat::guest::Block`]).
#[derive(Clone, Debug)]
pub struct Block {
    /// Its code.
    pub func: Func,
    /// Its exit sites.
    pub exits: Vec<ExitSite>,
    /// The pc it begins at.
    pub pc: u32,
    /// Its state: Thumb.
    pub thumb: bool,
    /// Its instructions.
    pub len: u32,
    /// The address ranges `[lo, hi)` of its code and literals; a write there drops it.
    pub spans: Vec<(u32, u32)>,
    /// The static exits that leave in the other state (a `BX` to a constant): their sites.
    pub flips: Vec<u16>,
    /// The computed exits: chain points a link with checks follows.
    pub dyns: Vec<u16>,
    /// Why it ended (diagnostics).
    pub why: &'static str,
    /// Its resume points ([`FrontOptions::resumes`]).
    pub resumes: Vec<ResumeSite>,
}

/// A pc a run may begin at inside a block ([`Block::resumes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResumeSite {
    /// The instruction's pc.
    pub pc: u32,
    /// The entry (1-based: the `n`-th of the code's resume points).
    pub entry: u16,
    /// The counts of the instructions before it, taken off the frame's counters at the entry
    /// (`ngfxe_xlat::build::ResumeMark::counts`).
    pub counts: [i64; ngfxe_xlat::frame::NCTR],
}

impl Block {
    /// The state a static exit at `site` leaves in: the block's, or the other where the exit flips it.
    #[must_use]
    pub fn exit_thumb(&self, site: u16) -> bool {
        exit_thumb(self.thumb, &self.flips, site)
    }
}

/// [`Block::exit_thumb`] for the dispatcher's kept block.
#[must_use]
pub(crate) fn exit_thumb(thumb: bool, flips: &[u16], site: u16) -> bool {
    thumb != flips.contains(&site)
}

impl ngfxe_xlat::guest::Block for Block {
    fn func(&self) -> &Func {
        &self.func
    }

    fn func_mut(&mut self) -> &mut Func {
        &mut self.func
    }

    fn exits(&self) -> &[ExitSite] {
        &self.exits
    }

    /// One step: every instruction after the first checks the budget before it runs.
    fn need(&self) -> u64 {
        1
    }
}

/// How an instruction left the block.
pub(crate) enum Flow {
    /// The block goes on after it.
    Next,
    /// It ended the block.
    Ended,
    /// A static branch the block follows: it goes on at the target.
    Jump(u32),
}

/// What an instruction's translation reads.
pub(crate) struct At<'a> {
    pub(crate) src: &'a dyn Src,
    /// The block's window.
    pub(crate) win: Window,
    pub(crate) w: Waits,
    /// R15 as the instruction reads it: its address + 8 (ARM), + 4 (Thumb).
    pub(crate) pcv: u32,
    /// The instruction's side exit.
    pub(crate) side: u16,
    /// Thumb.
    pub(crate) thumb: bool,
    /// Journal every write's old value (the lockstep).
    pub(crate) journal: bool,
    /// The executable windows a computed target may land in.
    pub(crate) wins: &'a [Window],
    /// The instructions the block holds so far.
    pub(crate) seen: &'a [u32],
    /// The block's room left for instructions.
    pub(crate) room: u32,
    /// The static branches it follows ([`FrontOptions::follow`]).
    pub(crate) follow: u8,
    /// It ends at another block's entry ([`FrontOptions::split`]).
    pub(crate) split: bool,
}

/// What an instruction adds to its block beside its code.
#[derive(Default)]
pub(crate) struct Out {
    /// The literals it read at translation.
    pub(crate) literals: Vec<u32>,
    /// The static exits into the other state.
    pub(crate) flips: Vec<u16>,
    /// The computed exits.
    pub(crate) dyns: Vec<u16>,
    /// N and Z last set from a 32-bit result, in the TI915T's blocks ([`crate::ti925t::front`]).
    pub(crate) result: bool,
    /// The instruction may have taken its line from the instruction cache ([`crate::ti925t::front`]).
    pub(crate) refetch: bool,
}

/// One instruction's translation.
pub(crate) struct Ix<'a, 'b> {
    pub(crate) b: &'b mut B,
    pub(crate) at: &'b At<'a>,
    pub(crate) out: &'b mut Out,
}

/// A computed target's windows: each with whether the target lies in it (0 or 1).
pub(crate) type Ins = Vec<(Window, Val)>;

impl Ix<'_, '_> {
    /// Register `i`'s value as the instruction found it; R15 is the instruction's address + 8 (+ 4 in Thumb).
    pub(crate) fn reg(&mut self, i: usize) -> Val {
        if i == 15 {
            Val::C(i64::from(self.at.pcv))
        } else {
            let v = self.b.ld(R[i]);
            self.b.copy(v)
        }
    }

    /// Register `i` (not R15) takes `v`'s low 32 bits.
    pub(crate) fn set(&mut self, i: usize, v: Val) {
        let v = self.b.and(v, Val::C(M));
        self.b.st(R[i], v);
    }

    /// `v`'s low 32 bits.
    pub(crate) fn m32(&mut self, v: Val) -> Val {
        self.b.and(v, Val::C(M))
    }

    /// Bit 31 of `v` (0 or 1).
    pub(crate) fn bit31(&mut self, v: Val) -> Val {
        let s = self.b.shru(v, 31);
        self.b.and(s, Val::C(1))
    }

    /// N and Z from the 32-bit result `d` (kept as it: N its bit 31, Z its being 0).
    pub(crate) fn nz(&mut self, d: Val) {
        self.b.st(FNZ, d);
    }

    /// `_additionS` of `d`, the 32-bit sum of `m` and `n` with no carry in: N, Z, C, V. C (`ARM_CARRY_FROM`) is `d`
    /// below `m`: the sum wrapped exactly then, as `n` is below 2³².
    pub(crate) fn add_flags(&mut self, m: Val, n: Val, d: Val) {
        self.nz(d);
        let c = self.b.ltu(d, m);
        self.b.st(FC, c);
        self.add_v(m, n, d);
    }

    /// `_additionS` of a sum with C added in (ADC: `d` the 32-bit `m + n + C`, which may equal `m` with a carry out):
    /// N, Z, C (`ARM_CARRY_FROM`: bit 31 of `m` and of `n` together above bit 31 of `d`), V.
    pub(crate) fn adc_flags(&mut self, m: Val, n: Val, d: Val) {
        self.nz(d);
        let (m31, n31, d31) = (self.bit31(m), self.bit31(n), self.bit31(d));
        let s = self.b.add(m31, n31);
        let c = self.b.bin(Bin::GtU, s, d31);
        self.b.st(FC, c);
        self.add_v(m, n, d);
    }

    /// An addition's V, `ARM_V_ADDITION` (operands of one sign, the sum of the other), as bit 31 of
    /// `(m ^ d) & (n ^ d)`.
    fn add_v(&mut self, m: Val, n: Val, d: Val) {
        let md = self.b.xor(m, d);
        let nd = self.b.xor(n, d);
        let both = self.b.and(md, nd);
        let v = self.bit31(both);
        self.b.st(FV, v);
    }

    /// `_subtractionS`: N, Z, C (M ≥ N, unsigned), V.
    pub(crate) fn sub_flags(&mut self, m: Val, n: Val, d: Val) {
        self.nz(d);
        let c = self.b.geu(m, n);
        self.b.st(FC, c);
        self.sub_v(m, n, d);
    }

    /// `ARM_SUBTRACTION_CARRY_S`'s flags: N, Z, C (M ≥ N + borrow, wider than 32 bits), V.
    pub(crate) fn sbc_flags(&mut self, m: Val, n: Val, d: Val, borrow: Val) {
        self.nz(d);
        let nb = self.b.add(n, borrow);
        let c = self.b.geu(m, nb);
        self.b.st(FC, c);
        self.sub_v(m, n, d);
    }

    /// A subtraction's V, `ARM_V_SUBTRACTION` (the operands' signs differ, the difference's is not `m`'s) as bit 31 of
    /// `(m ^ n) & (m ^ d)`.
    fn sub_v(&mut self, m: Val, n: Val, d: Val) {
        let mn = self.b.xor(m, n);
        let md = self.b.xor(m, d);
        let both = self.b.and(mn, md);
        let v = self.bit31(both);
        self.b.st(FV, v);
    }

    /// `_neutralS`: N, Z, C := `shifterCarryOut`'s low bit.
    pub(crate) fn neutral_s(&mut self, d: Val, sco: Val) {
        self.nz(d);
        let c = self.b.and(sco, Val::C(1));
        self.b.st(FC, c);
    }

    /// C as the instruction found it (0 or 1).
    pub(crate) fn cflag(&mut self) -> Val {
        let c = self.b.ld(FC);
        self.b.copy(c)
    }

    /// Whether condition `c` passes (0 or 1; `AL` a constant 1).
    pub(crate) fn cond(&mut self, c: u32) -> Val {
        if c & 0xF == 0xE {
            return Val::C(1);
        }
        let b = &mut *self.b;
        let (nz, cf, v) = (b.ld(FNZ), b.ld(FC), b.ld(FV));
        let (nz, cf, v) = (b.copy(nz), b.copy(cf), b.copy(v));
        let n = b.shru(nz, 31);
        let z = b.eqz(nz);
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

    /// Leaves at the instruction's side exit where `bad` is not 0.
    pub(crate) fn guard_bad(&mut self, bad: Val) -> Translated<()> {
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

    /// A data read through the soft TLB (the side exit on a miss), big-endian, `w` wide.
    pub(crate) fn read(&mut self, a: Val, w: W) -> Val {
        self.b.st(VA, a);
        self.b.read(a, Acc::new(w, Order::Be, self.at.side))
    }

    /// Leaves at the side exit where the journal has no room for the instruction's `n` writes ([`JCAP`]).
    pub(crate) fn journal_room(&mut self, n: u32) -> Translated<()> {
        if !self.at.journal {
            return Ok(());
        }
        let j = self.b.ld(JIDX);
        let j = self.b.copy(j);
        let end = self.b.add(j, Val::C(i64::from(n)));
        let bad = self.b.bin(Bin::GtU, end, Val::C(i64::from(JCAP)));
        self.guard_bad(bad)
    }

    /// The hop's record at a journaled block's top ([`JHOP`]); with no room the block leaves at its first side exit.
    pub(crate) fn hop_record(&mut self, key: u32) -> Translated<()> {
        self.journal_room(JHOP)?;
        let j = self.b.ld(JIDX);
        let j = self.b.copy(j);
        let e = self.b.mul(j, Val::C(i64::from(JENTRY)));
        let e = self.b.add(e, Val::C(i64::from(JVA)));
        let steps = self.b.steps_now();
        let mut words = alloc::vec![Val::C(i64::from(key)), steps, Val::C(0), Val::C(0)];
        for i in 0..15 {
            let r = self.reg(i);
            words.push(r);
        }
        let nz = self.b.ld(FNZ);
        let nz = self.b.copy(nz);
        let c = self.cflag();
        let v = self.b.ld(FV);
        let v = self.b.copy(v);
        let v2 = self.b.shl(v, 1);
        let cv = self.b.or(c, v2);
        let so = self.b.ld(SO);
        let so = self.b.copy(so);
        let sco = self.b.ld(SCO);
        let sco = self.b.copy(sco);
        words.extend([nz, cv, so, sco, Val::C(0)]);
        let w32 = Acc::new(W::B32, Order::Be, self.at.side);
        for (k, w) in words.into_iter().enumerate() {
            let a = self.b.add(e, Val::C(4 * k as i64));
            self.b.write(a, w, w32);
        }
        let j1 = self.b.add(j, Val::C(i64::from(JHOP)));
        self.b.st(JIDX, j1);
        Ok(())
    }

    /// A data write, journaled first in a journaled block.
    pub(crate) fn write(&mut self, a: Val, v: Val, w: W) {
        self.b.st(VA, a);
        let acc = Acc::new(w, Order::Be, self.at.side);
        if self.at.journal {
            let old = self.b.read(a, acc);
            let old = self.b.copy(old);
            let j = self.b.ld(JIDX);
            let j = self.b.copy(j);
            let e = self.b.mul(j, Val::C(i64::from(JENTRY)));
            let e = self.b.add(e, Val::C(i64::from(JVA)));
            let w32 = Acc::new(W::B32, Order::Be, self.at.side);
            self.b.write(e, a, w32);
            let e4 = self.b.add(e, Val::C(4));
            self.b.write(e4, old, w32);
            let e8 = self.b.add(e, Val::C(8));
            self.b.write(e8, Val::C(i64::from(w.bytes())), w32);
            let j1 = self.b.add(j, Val::C(1));
            self.b.st(JIDX, j1);
        }
        self.b.write(a, v, acc);
    }

    /// A block transfer's `bytes` from `first` stay in one page (each access then hits as the first does).
    pub(crate) fn one_page(&mut self, first: Val, bytes: u32) -> Translated<()> {
        let off = self.b.and(first, Val::C(0xFFF));
        let end = self.b.add(off, Val::C(i64::from(bytes)));
        let bad = self.b.bin(Bin::GtU, end, Val::C(0x1000));
        self.guard_bad(bad)
    }

    /// The instruction's counts: a step, one of its state, `cycles`.
    pub(crate) fn count(&mut self, cycles: i64) {
        count(self.b, self.at.thumb, cycles);
    }

    /// Whether the block follows a static branch to `to` in its own state (counting the branch if so): the target is
    /// in the block's window, translatable, no stop and not already in the block (a back edge is linked), and the
    /// block has room.
    pub(crate) fn follow(&mut self, to: u32, cycles_before: i64, call: bool) -> Option<Flow> {
        let at = self.at;
        let width = if at.thumb { 2 } else { 4 };
        if at.follow < if call { 2 } else { 1 }
            || (at.split && at.src.entry(to, at.thumb))
            || !at.win.holds(to, width)
            || at.room < FOLLOW_ROOM
            || at.seen.contains(&to)
            || !at.src.ok(to)
            || at.src.stop(to, at.thumb)
        {
            return None;
        }
        let refill = if at.thumb { at.w.r16 } else { at.w.r32 };
        self.count(cycles_before + refill);
        Some(Flow::Jump(to))
    }

    /// Ends the block at the static target `to` in state `thumb` (its refill counted), `before` the exit path's own
    /// writes: an [`ExitKind::End`] exit, or [`ExitKind::Recheck`] at a stop.
    pub(crate) fn exit_static(
        &mut self,
        to: u32,
        thumb: bool,
        cycles_before: i64,
        before: impl FnOnce(&mut B),
    ) -> Translated<()> {
        let refill = refill_at(self.at, to, thumb)?;
        let kind = if self.at.src.stop(to, thumb) {
            ExitKind::Recheck
        } else {
            ExitKind::End
        };
        let me = self.at.thumb;
        let site = self.b.exit_with(kind, Val::C(i64::from(to)), |b| {
            before(b);
            count(b, me, cycles_before + refill);
        });
        if thumb != me {
            self.out.flips.push(site);
        }
        Ok(())
    }

    /// [`Ix::exit_static`] where `p` holds, in the instruction's state; otherwise the block goes on.
    pub(crate) fn exit_static_if(
        &mut self,
        p: Val,
        to: u32,
        cycles_before: i64,
        before: impl FnOnce(&mut B),
    ) -> Translated<()> {
        let me = self.at.thumb;
        let refill = refill_at(self.at, to, me)?;
        let kind = if self.at.src.stop(to, me) {
            ExitKind::Recheck
        } else {
            ExitKind::End
        };
        self.b.if_(
            p,
            |b| {
                b.exit_with(kind, Val::C(i64::from(to)), |b| {
                    before(b);
                    count(b, me, cycles_before + refill);
                });
            },
            |_| {},
        );
        Ok(())
    }

    /// Checks that a computed target `to` (masked) lies, two words, inside an executable window, else leaves at the
    /// side exit (before any register write). Returns the windows, each with whether `to` lies in it.
    pub(crate) fn guard_target(&mut self, to: Val) -> Translated<Ins> {
        let mut any = Val::C(0);
        let mut ins = Vec::new();
        for &w in self.at.wins {
            let lo = self.b.geu(to, Val::C(i64::from(w.base)));
            let end = self.b.add(to, Val::C(8));
            let hi = self.b.bin(Bin::LeU, end, Val::C(i64::from(w.end)));
            let inw = self.b.and(lo, hi);
            any = self.b.or(any, inw);
            ins.push((w, inw));
        }
        let bad = self.b.eqz(any);
        self.guard_bad(bad)?;
        Ok(ins)
    }

    /// Ends the block at the computed target `to` in state `t` (0 or 1): counts `cycles_before` and the refill at the
    /// target's window (`ins`, from [`Ix::guard_target`]), and writes the pc and state ([`Block::dyns`]).
    pub(crate) fn leave(&mut self, to: Val, t: Val, cycles_before: i64, ins: &[(Window, Val)]) {
        let mut refill = Val::C(0);
        for &(w, inw) in ins {
            let ws = Waits::of(&w);
            let r = self.b.select(t, Val::C(ws.r16), Val::C(ws.r32));
            refill = self.b.select(inw, r, refill);
        }
        let me = self.at.thumb;
        let site = self.b.exit_with(ExitKind::End, to, |b| {
            count(b, me, cycles_before);
            b.count_val(CYCLES, refill);
            b.st(THUMB, t);
        });
        match (to, t) {
            (Val::C(_), Val::C(tc)) => {
                if (tc != 0) != me {
                    self.out.flips.push(site);
                }
            }
            (Val::C(_), Val::V(_)) => {}
            _ => self.out.dyns.push(site),
        }
    }

    /// A fresh variable holding 0 (a count an arm of a condition sets).
    pub(crate) fn zero_var(&mut self) -> u32 {
        let v = self.b.var();
        self.b.emit(Inst::Set(v, Val::C(0)));
        v
    }
}

/// An instruction's counts on `b`: a step, one of its state, `cycles`.
pub(crate) fn count(b: &mut B, thumb: bool, cycles: i64) {
    b.count(STEPS, 1);
    b.count(if thumb { THUMB_N } else { ARM_N }, 1);
    b.count(CYCLES, cycles);
}

/// A refill's cycles at the static target `to` in state `thumb`: at its window's wait states.
pub(crate) fn refill_at(at: &At<'_>, to: u32, thumb: bool) -> Translated<i64> {
    let width = if thumb { 2 } else { 4 };
    let tw = at
        .src
        .window(to)
        .filter(|t| t.holds(to, width))
        .ok_or(no("a branch to no executable window"))?;
    let w = Waits::of(&tw);
    Ok(if thumb { w.r16 } else { w.r32 })
}

/// How a block is made ([`make_with`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrontOptions {
    /// Every write's old value journaled, and the hop's record at its top (the lockstep's blocks).
    pub journal: bool,
    /// The IR's clean-up ([`ngfxe_xlat::opt::clean`]: copies and constants propagated, dead definitions dropped).
    pub clean: bool,
    /// ... its width rules too (`Caps::widths`; false natively, where Cranelift's code runs slower with them).
    pub widths: bool,
    /// The static branches a block follows into its window: 2 all, 1 jumps but not calls (`BL`: a chain point), 0
    /// none. Following calls compiles a function's body into every block that calls it.
    pub follow: u8,
    /// A block ends at another block's entry ([`Src::entry`]), so that code is compiled once.
    pub split: bool,
    /// A resume point at each instruction but the first (`Builder::resume_point`), for a run that left a block mid-way
    /// ([`Block::resumes`]).
    pub resumes: bool,
}

impl Default for FrontOptions {
    /// Not journaled, cleaned up with the width rules.
    fn default() -> FrontOptions {
        FrontOptions {
            journal: false,
            clean: true,
            widths: true,
            follow: 2,
            split: false,
            resumes: false,
        }
    }
}

/// The block at `pc` in state `thumb`, journaled for the lockstep where `journal`; every clean-up rule on.
///
/// # Errors
///
/// Where no instruction of it translates: why the first is the interpreter's.
pub fn make(src: &dyn Src, pc: u32, thumb: bool, journal: bool) -> Result<Block, &'static str> {
    make_with(
        src,
        pc,
        thumb,
        &FrontOptions {
            journal,
            ..FrontOptions::default()
        },
    )
}

/// The block at `pc` in state `thumb`, made as `opts` says.
///
/// # Errors
///
/// Where no instruction of it translates: why the first is the interpreter's.
pub fn make_with(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
    let journal = opts.journal;
    let win = src.window(pc).ok_or("no executable window")?;
    let width = if thumb { 2 } else { 4 };
    let mut b = B::new(&[]);
    b.clean = opts.clean;
    b.widths = opts.widths;
    let mut x = pc;
    // past the last instruction the block holds
    let mut end = pc;
    let mut n = 0u32;
    let mut ended = false;
    let mut why = "the block's longest";
    let mut out = Out::default();
    let wins = src.windows();
    let mut segs: Vec<(u32, u32)> = Vec::new();
    let mut seg = pc;
    let mut seen: Vec<u32> = Vec::new();
    // the resume points marked: each one's index among the builder's marks and its instruction's pc
    let mut points: Vec<(usize, u32)> = Vec::new();
    while n < MAX_INSNS {
        if !win.holds(x, width) {
            why = "the window's end";
            break;
        }
        if !src.ok(x) {
            why = "an instruction not seen, or a landmark";
            break;
        }
        if n > 0 && src.stop(x, thumb) {
            // a stop: the block and the run end before it
            b.exit_with(ExitKind::Recheck, Val::C(i64::from(x)), |_| {});
            ended = true;
            why = "a stop";
            break;
        }
        if n > 0 && opts.split && src.entry(x, thumb) {
            // another block's entry: a chain point
            b.exit_with(ExitKind::End, Val::C(i64::from(x)), |_| {});
            ended = true;
            why = "another block's entry";
            break;
        }
        if opts.resumes && n > 0 {
            // a resume point: the code from here assumes nothing from the code before it
            b.forget_all();
            if let Some(k) = b.resume_point() {
                points.push((k, x));
            }
        }
        let cp = b.checkpoint();
        let mark = (out.literals.len(), out.flips.len(), out.dyns.len());
        // no room for this instruction: the block ends before it
        if n > 0 {
            let s = b.steps_now();
            let budget = Val::V(b.budget);
            let over = b.geu(s, budget);
            b.if_(
                over,
                |b| {
                    b.exit_with(ExitKind::Recheck, Val::C(i64::from(x)), |_| {});
                },
                |_| {},
            );
        }
        let side = b.side_site(x);
        seen.push(x);
        let at = At {
            src,
            win,
            w: Waits::of(&win),
            pcv: x.wrapping_add(2 * width),
            side,
            thumb,
            journal,
            wins: &wins,
            seen: &seen,
            room: MAX_INSNS - n,
            follow: opts.follow,
            split: opts.split,
        };
        let mut ix = Ix {
            b: &mut b,
            at: &at,
            out: &mut out,
        };
        // the hop's record at a journaled block's top and at each resume point
        let hop = if journal && (n == 0 || opts.resumes) {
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
                seen.pop();
                why = w;
                break;
            }
        }
    }
    if n == 0 {
        return Err(why);
    }
    if !ended {
        b.exit_with(ExitKind::End, Val::C(i64::from(x)), |_| {});
    }
    let fin = b.finish(&[]);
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
    func.chains = fin
        .exits
        .iter()
        .enumerate()
        .filter(|(i, e)| e.kind == ExitKind::End && (e.pc.is_some() || out.dyns.iter().any(|&d| usize::from(d) == *i)))
        .filter_map(|(i, _)| u16::try_from(i).ok())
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
pub(crate) mod tests;
