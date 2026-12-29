// SPDX-License-Identifier: MPL-2.0

//! **The Thumb instructions** (`arch/exec_thumb.rs`). A value moved, added or popped into r15 loses its bit 0 and the
//! state stays Thumb (ARMv4T's `POP` does not interwork); `BX` alone goes to ARM. `BL` is two instructions: with both
//! in the block its target is known.

use ngfxe_isa_arm::arm::{BlockDir, Shift};
use ngfxe_isa_arm::arm9;
use ngfxe_isa_arm::thumb::{ThumbAluOp, ThumbClass};
use ngfxe_xlat::field::W;
use ngfxe_xlat::frame::CYCLES;
use ngfxe_xlat::ir::Val;

use super::arm::product;
use super::{Flow, Ix, M, Translated, c32, no};

/// A Thumb branch target's bits: all but bit 0.
const TARGET: u32 = 0xFFFF_FFFE;

/// Why the interpreter keeps `op` of class `class`; `None` for the forms translated here.
fn left(op: u32, class: ThumbClass) -> Option<&'static str> {
    match class {
        ThumbClass::Add4 { h1, h2 } | ThumbClass::Cmp3 { h1, h2 } | ThumbClass::Mov3 { h1, h2 } if !h1 && !h2 => {
            Some("a high-register form of two low registers")
        }
        ThumbClass::Cmp3 { h1: true, .. } if op & 7 == 7 => Some("a Thumb CMP of r15"),
        ThumbClass::Push | ThumbClass::Pop | ThumbClass::Stmia | ThumbClass::Ldmia if op & 0xFF == 0 => {
            Some("an empty register list")
        }
        ThumbClass::Swi => Some("SWI"),
        ThumbClass::Bkpt | ThumbClass::Ill => Some("an undefined slot"),
        _ => None,
    }
}

/// Whether an instruction of `class` may leave at its side exit: what it waits for is asked at its end then.
fn guarded(class: ThumbClass) -> bool {
    use ThumbClass::{
        Ldmia, Ldr1, Ldr2, Ldr3, Ldr4, Ldrb1, Ldrb2, Ldrh1, Ldrh2, Ldrsb, Ldrsh, Pop, PopR, Push, PushR, Stmia, Str1,
        Str2, Str3, Strb1, Strb2, Strh1, Strh2,
    };
    matches!(
        class,
        Ldr1 | Ldr2 | Ldr3 | Ldr4 | Ldrb1 | Ldrb2 | Ldrh1 | Ldrh2 | Ldrsb | Ldrsh | Pop | PopR | Ldmia
    ) || matches!(
        class,
        Str1 | Str2 | Str3 | Strb1 | Strb2 | Strh1 | Strh2 | Push | PushR | Stmia
    )
}

/// The Thumb instruction `op`, translated into the block.
pub(super) fn insn(ix: &mut Ix<'_, '_>, op: u16) -> Translated<Flow> {
    let class = ThumbClass::of_opcode(op);
    let o = u32::from(op);
    if let Some(why) = left(o, class) {
        return Err(no(why));
    }
    let low = |at: u32| ((o >> at) & 7) as usize;
    let (rd, rs, rn, r8) = (low(0), low(3), low(6), low(8));
    let imm5 = (o >> 6) & 0x1F;
    let imm8 = o & 0xFF;
    if !guarded(class) {
        ix.waits();
    }
    // its time when it goes on to the next instruction (a conditional branch not taken), its load's interlock with it
    let il = ix.interlock(arm9::thumb_load(op, class))?;
    let units = ix.units(arm9::thumb_cycles(op, class, false) + il);
    // the accesses made
    let (mut reads, mut writes) = (0, 0);
    match class {
        ThumbClass::Lsl1 | ThumbClass::Lsr1 | ThumbClass::Asr1 => {
            let sh = match class {
                ThumbClass::Lsl1 => Shift::Lsl,
                ThumbClass::Lsr1 => Shift::Lsr,
                _ => Shift::Asr,
            };
            let v = ix.reg(rs);
            let (r, c) = ix.shift_imm(sh, v, imm5);
            ix.set(rd, r);
            ix.logic_flags(r, c);
        }
        ThumbClass::Add3 => {
            let (a, b) = (ix.reg(rs), ix.reg(rn));
            adds(ix, Some(rd), a, b, Val::C(0));
        }
        ThumbClass::Sub3 => {
            let (a, b) = (ix.reg(rs), ix.reg(rn));
            subs(ix, Some(rd), a, b, Val::C(0));
        }
        ThumbClass::Add1 => {
            let a = ix.reg(rs);
            adds(ix, Some(rd), a, c32(o >> 6 & 7), Val::C(0));
        }
        ThumbClass::Sub1 => {
            let a = ix.reg(rs);
            subs(ix, Some(rd), a, c32(o >> 6 & 7), Val::C(0));
        }
        ThumbClass::Mov1 => {
            ix.set(r8, c32(imm8));
            ix.nz(c32(imm8));
        }
        ThumbClass::Add2 => {
            let a = ix.reg(r8);
            adds(ix, Some(r8), a, c32(imm8), Val::C(0));
        }
        ThumbClass::Sub2 | ThumbClass::Cmp1 => {
            let a = ix.reg(r8);
            subs(ix, (class == ThumbClass::Sub2).then_some(r8), a, c32(imm8), Val::C(0));
        }
        ThumbClass::Alu(a) => alu(ix, a, rd, rs),
        ThumbClass::Add4 { h1, h2 } | ThumbClass::Mov3 { h1, h2 } => {
            let d = rd + if h1 { 8 } else { 0 };
            let mut v = ix.reg(rs + if h2 { 8 } else { 0 });
            if matches!(class, ThumbClass::Add4 { .. }) {
                let a = ix.reg(d);
                v = ix.add32(a, v);
            }
            if d == 15 {
                let to = ix.jump(v, TARGET);
                ix.leave(to, Val::C(1), 0, 3);
                return Ok(Flow::Ended);
            }
            ix.set(d, v);
        }
        ThumbClass::Cmp3 { h1, h2 } => {
            let a = ix.reg(rd + if h1 { 8 } else { 0 });
            let b = ix.reg(rs + if h2 { 8 } else { 0 });
            subs(ix, None, a, b, Val::C(0));
        }
        ThumbClass::Bx => {
            let m = ((o >> 3) & 0xF) as usize;
            if m == 15 && ix.at.pcv & 2 != 0 {
                return Err(no("a Thumb BX r15 at an address that is not a word's"));
            }
            let t = ix.reg(m);
            ix.bx(t);
            return Ok(Flow::Ended);
        }
        ThumbClass::Ldr3 => {
            let v = ix.literal(pc_relative(ix, imm8))?;
            ix.set(r8, v);
            reads = 1;
        }
        ThumbClass::Add5 => {
            let v = c32(pc_relative(ix, imm8));
            ix.set(r8, v);
        }
        ThumbClass::Ldr4 | ThumbClass::Str3 => {
            let sp = ix.reg(13);
            let a = ix.add32(sp, c32(imm8 << 2));
            (reads, writes) = transfer(ix, if class == ThumbClass::Ldr4 { LDR } else { STR }, r8, a)?;
        }
        ThumbClass::Add6 => {
            let sp = ix.reg(13);
            let v = ix.b.add(sp, c32(imm8 << 2));
            ix.set(r8, v);
        }
        ThumbClass::Add7 | ThumbClass::Sub4 => {
            let sp = ix.reg(13);
            let by = c32((o & 0x7F) << 2);
            let v = if class == ThumbClass::Add7 {
                ix.b.add(sp, by)
            } else {
                ix.b.sub(sp, by)
            };
            ix.set(13, v);
        }
        ThumbClass::Str2
        | ThumbClass::Strh2
        | ThumbClass::Strb2
        | ThumbClass::Ldrsb
        | ThumbClass::Ldr2
        | ThumbClass::Ldrh2
        | ThumbClass::Ldrb2
        | ThumbClass::Ldrsh => {
            let how = match class {
                ThumbClass::Str2 => STR,
                ThumbClass::Strh2 => STRH,
                ThumbClass::Strb2 => STRB,
                ThumbClass::Ldrsb => LDRSB,
                ThumbClass::Ldr2 => LDR,
                ThumbClass::Ldrh2 => LDRH,
                ThumbClass::Ldrb2 => LDRB,
                _ => LDRSH,
            };
            let (a, b) = (ix.reg(rs), ix.reg(rn));
            let a = ix.add32(a, b);
            (reads, writes) = transfer(ix, how, rd, a)?;
        }
        ThumbClass::Str1
        | ThumbClass::Ldr1
        | ThumbClass::Strb1
        | ThumbClass::Ldrb1
        | ThumbClass::Strh1
        | ThumbClass::Ldrh1 => {
            let how = match class {
                ThumbClass::Str1 => STR,
                ThumbClass::Ldr1 => LDR,
                ThumbClass::Strb1 => STRB,
                ThumbClass::Ldrb1 => LDRB,
                ThumbClass::Strh1 => STRH,
                _ => LDRH,
            };
            let base = ix.reg(rs);
            let a = ix.add32(base, c32(imm5 * how.w.bytes()));
            (reads, writes) = transfer(ix, how, rd, a)?;
        }
        ThumbClass::Push | ThumbClass::PushR | ThumbClass::Stmia => {
            let (rn, list, dir) = match class {
                ThumbClass::Stmia => (r8, imm8, BlockDir::Ia),
                ThumbClass::PushR => (13, imm8 | 1 << 14, BlockDir::Db),
                _ => (13, imm8, BlockDir::Db),
            };
            ix.block_store(rn, list, dir, true)?;
            writes = list.count_ones();
        }
        ThumbClass::Pop | ThumbClass::PopR | ThumbClass::Ldmia => {
            let (rn, list) = match class {
                ThumbClass::Ldmia => (r8, imm8),
                ThumbClass::PopR => (13, imm8 | 1 << 15),
                _ => (13, imm8),
            };
            reads = list.count_ones();
            if let Some(to) = ix.block_load(rn, list, BlockDir::Ia, true, TARGET)? {
                ix.waits();
                ix.leave(to, Val::C(1), reads, arm9::thumb_cycles(op, class, false));
                return Ok(Flow::Ended);
            }
        }
        ThumbClass::Bcond(c) => {
            let p = ix.cond(u32::from(c));
            let to = ix.at.pcv.wrapping_add(sext(imm8, 8) << 1);
            match p {
                Val::C(0) => {}
                Val::C(_) => {
                    ix.exit_static(to, true, 0, 3);
                    return Ok(Flow::Ended);
                }
                Val::V(_) => ix.exit_static_if(p, to, None),
            }
        }
        ThumbClass::B => {
            let to = ix.at.pcv.wrapping_add(sext(o, 11) << 1);
            if let Some(f) = ix.follow(to, false) {
                return Ok(f);
            }
            ix.exit_static(to, true, 0, 3);
            return Ok(Flow::Ended);
        }
        ThumbClass::Bl1 => ix.set(14, c32(ix.at.pcv.wrapping_add(sext(o, 11) << 12))),
        ThumbClass::Bl2 => {
            let lr = ix.reg(14);
            let t = ix.add32(lr, c32((o & 0x7FF) << 1));
            let to = ix.b.and(t, c32(TARGET));
            // the next instruction, its bit 0 set
            let link = c32(ix.at.pcv.wrapping_sub(2) | 1);
            if let Val::C(to) = to {
                // the pair's first half in the block: a static call
                ix.set(14, link);
                if let Some(f) = ix.follow(to as u32, true) {
                    return Ok(f);
                }
                ix.exit_static(to as u32, true, 0, 3);
            } else {
                ix.set(14, link);
                ix.leave(to, Val::C(1), 0, 3);
            }
            return Ok(Flow::Ended);
        }
        ThumbClass::Swi | ThumbClass::Bkpt | ThumbClass::Ill => return Err(no("a class left to the interpreter")),
    }
    ix.waits();
    ix.count(reads, writes, units);
    Ok(Flow::Next)
}

/// `v`'s low `bits` bits, sign-extended to 32.
fn sext(v: u32, bits: u32) -> u32 {
    ((v << (32 - bits)) as i32 >> (32 - bits)) as u32
}

/// The word address `imm8` words past r15's word.
fn pc_relative(ix: &Ix<'_, '_>, imm8: u32) -> u32 {
    (ix.at.pcv & !2).wrapping_add(imm8 << 2)
}

/// `a + b + carry` into `rd`, where given, and its flags.
fn adds(ix: &mut Ix<'_, '_>, rd: Option<usize>, a: Val, b: Val, carry: Val) {
    let wide = ix.b.add(a, b);
    let wide = ix.b.add(wide, carry);
    let r = ix.m32(wide);
    if let Some(rd) = rd {
        ix.set(rd, r);
    }
    ix.add_flags(a, b, wide, r);
}

/// `a − b − borrow` into `rd`, where given, and its flags.
fn subs(ix: &mut Ix<'_, '_>, rd: Option<usize>, a: Val, b: Val, borrow: Val) {
    let r = ix.sub32(a, b, borrow);
    if let Some(rd) = rd {
        ix.set(rd, r);
    }
    ix.sub_flags(a, b, borrow, r);
}

/// A single transfer: its width, a store or a load, and whether the load sign-extends.
#[derive(Clone, Copy)]
struct How {
    w: W,
    store: bool,
    signed: bool,
}

const STR: How = how(W::B32, true, false);
const STRH: How = how(W::B16, true, false);
const STRB: How = how(W::B8, true, false);
const LDR: How = how(W::B32, false, false);
const LDRH: How = how(W::B16, false, false);
const LDRB: How = how(W::B8, false, false);
const LDRSB: How = how(W::B8, false, true);
const LDRSH: How = how(W::B16, false, true);

const fn how(w: W, store: bool, signed: bool) -> How {
    How { w, store, signed }
}

/// The transfer `h` of `rd` at `a`: its reads and writes.
fn transfer(ix: &mut Ix<'_, '_>, h: How, rd: usize, a: Val) -> Translated<(u32, u32)> {
    if h.store {
        let v = ix.reg(rd);
        ix.store(a, &[v], h.w)?;
        return Ok((0, 1));
    }
    let mut v = ix.load1(a, h.w)?;
    if h.signed {
        v = ix.b.sext(v, 8 * h.w.bytes() as u8);
    }
    ix.set(rd, v);
    Ok((1, 0))
}

/// The register ALU operations (format 4).
fn alu(ix: &mut Ix<'_, '_>, op: ThumbAluOp, rd: usize, rs: usize) {
    let (a, b) = (ix.reg(rd), ix.reg(rs));
    let r = match op {
        ThumbAluOp::And | ThumbAluOp::Tst => ix.b.and(a, b),
        ThumbAluOp::Eor => ix.b.xor(a, b),
        ThumbAluOp::Orr => ix.b.or(a, b),
        ThumbAluOp::Bic => {
            let not = ix.b.xor(b, Val::C(M));
            ix.b.and(a, not)
        }
        ThumbAluOp::Mvn => ix.b.xor(b, Val::C(M)),
        ThumbAluOp::Lsl | ThumbAluOp::Lsr | ThumbAluOp::Asr | ThumbAluOp::Ror => {
            let sh = match op {
                ThumbAluOp::Lsl => Shift::Lsl,
                ThumbAluOp::Lsr => Shift::Lsr,
                ThumbAluOp::Asr => Shift::Asr,
                _ => Shift::Ror,
            };
            let amount = ix.b.and(b, Val::C(0xFF));
            let (r, c) = ix.shift_reg(sh, a, amount);
            ix.set(rd, r);
            ix.logic_flags(r, Some(c));
            return;
        }
        ThumbAluOp::Adc => {
            let c = ix.cflag();
            adds(ix, Some(rd), a, b, c);
            return;
        }
        ThumbAluOp::Sbc => {
            let borrow = ix.borrow();
            subs(ix, Some(rd), a, b, borrow);
            return;
        }
        ThumbAluOp::Neg => {
            subs(ix, Some(rd), Val::C(0), b, Val::C(0));
            return;
        }
        ThumbAluOp::Cmp => {
            subs(ix, None, a, b, Val::C(0));
            return;
        }
        ThumbAluOp::Cmn => {
            adds(ix, None, a, b, Val::C(0));
            return;
        }
        ThumbAluOp::Mul => {
            // ARM's `MULS Rd, Rs, Rd`: the multiplier operand is Rd as it was
            let m = ix.multiplier(a, true);
            ix.b.count_val(CYCLES, m);
            let p = ix.b.mul(a, b);
            product(ix, rd, p, true);
            return;
        }
    };
    // the logical ones: N and Z, C and V as they were
    if op != ThumbAluOp::Tst {
        ix.set(rd, r);
    }
    ix.nz(r);
}
