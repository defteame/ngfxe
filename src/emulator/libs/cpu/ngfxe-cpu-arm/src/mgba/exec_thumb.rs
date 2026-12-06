// SPDX-License-Identifier: MPL-2.0

//! The Thumb instructions: a port of mGBA's `isa-thumb.c` (MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau) with the
//! DCT-4 changes to it (`LDR` rotates in the core; `POP {}` refills; the binding's block transfers, word by word).
//!
//! The corners kept: `MUL` sets N and Z and leaves C; the additions and subtractions clear bits 31:24 before setting
//! the flags, `SBC` keeps bits 27:24; `BL` is two instructions, the first leaving `PC + (offset << 12)` in LR (an
//! interrupt may land between them); BLX(2) and the `1101 1110` slot are undefined; `LDRSH` at an odd address
//! sign-extends a byte.
//!
//! Every handler returns its `currentCycles` as mGBA's `DEFINE_INSTRUCTION_THUMB` accumulates it (the prefetch
//! `1 + S16`, a data access's `N16 − S16`, a register shift's 1, `MUL`'s wait, each refill's `2 + N + S`).

use ngfxe_isa_arm::arm::BlockDir;
use ngfxe_isa_arm::thumb::{ThumbAluOp, ThumbClass};

use crate::mgba::MgbaBus;
use crate::mgba::cpu::{Arm7tdmi, Handler};
use crate::mgba::exec_arm::smul_wait;
use crate::regs::{LR, PC, SP, psr};
use crate::variant::CoreVariant;

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// `THUMB_NEUTRAL_S`: N and Z.
    #[inline(always)]
    fn t_nz(&mut self, d: u32) {
        self.set_nz(d, d == 0);
    }

    /// CPSR.C := `c` (0 or 1).
    #[inline(always)]
    fn set_c(&mut self, c: u32) {
        self.core.cpsr = (self.core.cpsr & !psr::C) | ((c & 1) << 29);
    }
}

// --- format 1: shifts by an immediate --------------------------------------------------------------------------

fn lsl1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let imm = (op >> 6) & 0x1F;
    let rd = (op & 7) as usize;
    let rm = ((op >> 3) & 7) as usize;
    let v = cpu.core.gprs[rm];
    if imm == 0 {
        cpu.core.gprs[rd] = v;
    } else {
        cpu.set_c((v >> (32 - imm)) & 1);
        cpu.core.gprs[rd] = v << imm;
    }
    let d = cpu.core.gprs[rd];
    cpu.t_nz(d);
    cpu.prefetch_cycles_16()
}

fn lsr1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let imm = (op >> 6) & 0x1F;
    let rd = (op & 7) as usize;
    let rm = ((op >> 3) & 7) as usize;
    let v = cpu.core.gprs[rm];
    if imm == 0 {
        cpu.set_c(v >> 31);
        cpu.core.gprs[rd] = 0;
    } else {
        cpu.set_c((v >> (imm - 1)) & 1);
        cpu.core.gprs[rd] = v >> imm;
    }
    let d = cpu.core.gprs[rd];
    cpu.t_nz(d);
    cpu.prefetch_cycles_16()
}

fn asr1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let imm = (op >> 6) & 0x1F;
    let rd = (op & 7) as usize;
    let rm = ((op >> 3) & 7) as usize;
    let v = cpu.core.gprs[rm];
    if imm == 0 {
        cpu.set_c(v >> 31);
        cpu.core.gprs[rd] = if v >> 31 != 0 { 0xFFFF_FFFF } else { 0 };
    } else {
        cpu.set_c((v >> (imm - 1)) & 1);
        cpu.core.gprs[rd] = ((v as i32) >> imm) as u32;
    }
    let d = cpu.core.gprs[rd];
    cpu.t_nz(d);
    cpu.prefetch_cycles_16()
}

// --- format 2 and 3: add, subtract, move, compare ---------------------------------------------------------------

/// `THUMB_ADDITION(D, M, N)`.
#[inline(always)]
fn t_addition<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, rd: usize, m: u32, n: u32) {
    let d = m.wrapping_add(n);
    cpu.core.gprs[rd] = d;
    cpu.addition_s(m, n, d);
}

/// `THUMB_SUBTRACTION(D, M, N)`.
#[inline(always)]
fn t_subtraction<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, rd: usize, m: u32, n: u32) {
    let d = m.wrapping_sub(n);
    cpu.core.gprs[rd] = d;
    cpu.subtraction_s(m, n, d);
}

fn add3<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let (rm, rd, rn) = (((op >> 6) & 7) as usize, (op & 7) as usize, ((op >> 3) & 7) as usize);
    let (m, n) = (cpu.core.gprs[rn], cpu.core.gprs[rm]);
    t_addition(cpu, rd, m, n);
    cpu.prefetch_cycles_16()
}

fn sub3<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let (rm, rd, rn) = (((op >> 6) & 7) as usize, (op & 7) as usize, ((op >> 3) & 7) as usize);
    let (m, n) = (cpu.core.gprs[rn], cpu.core.gprs[rm]);
    t_subtraction(cpu, rd, m, n);
    cpu.prefetch_cycles_16()
}

fn add1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let (imm, rd, rn) = ((op >> 6) & 7, (op & 7) as usize, ((op >> 3) & 7) as usize);
    let m = cpu.core.gprs[rn];
    t_addition(cpu, rd, m, imm);
    cpu.prefetch_cycles_16()
}

fn sub1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let (imm, rd, rn) = ((op >> 6) & 7, (op & 7) as usize, ((op >> 3) & 7) as usize);
    let m = cpu.core.gprs[rn];
    t_subtraction(cpu, rd, m, imm);
    cpu.prefetch_cycles_16()
}

fn mov1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let rd = ((op >> 8) & 7) as usize;
    let imm = op & 0xFF;
    cpu.core.gprs[rd] = imm;
    cpu.t_nz(imm);
    cpu.prefetch_cycles_16()
}

fn cmp1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let rd = ((op >> 8) & 7) as usize;
    let imm = op & 0xFF;
    let m = cpu.core.gprs[rd];
    cpu.subtraction_s(m, imm, m.wrapping_sub(imm));
    cpu.prefetch_cycles_16()
}

fn add2<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let rd = ((op >> 8) & 7) as usize;
    let m = cpu.core.gprs[rd];
    t_addition(cpu, rd, m, op & 0xFF);
    cpu.prefetch_cycles_16()
}

fn sub2<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let rd = ((op >> 8) & 7) as usize;
    let m = cpu.core.gprs[rd];
    t_subtraction(cpu, rd, m, op & 0xFF);
    cpu.prefetch_cycles_16()
}

// --- format 4: the register ALU operations ----------------------------------------------------------------------

/// The register ALU operations: the register-specified shifts cost one more (`++currentCycles`); `MUL` the
/// multiplier's wait (`ARM_WAIT_SMUL` of Rd, before the write) and `N16 − S16`.
fn alu<V: CoreVariant, B: MgbaBus, const OP: u8>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let mut cur = cpu.prefetch_cycles_16();
    let rd = (op & 7) as usize;
    let rn = ((op >> 3) & 7) as usize;
    let d = cpu.core.gprs[rd];
    let n = cpu.core.gprs[rn];
    match OP {
        0 => {
            let r = d & n;
            cpu.core.gprs[rd] = r;
            cpu.t_nz(r);
        }
        1 => {
            let r = d ^ n;
            cpu.core.gprs[rd] = r;
            cpu.t_nz(r);
        }
        2 => {
            // LSL2
            let rs = n & 0xFF;
            if rs != 0 {
                if rs < 32 {
                    cpu.set_c((d >> (32 - rs)) & 1);
                    cpu.core.gprs[rd] = d << rs;
                } else {
                    cpu.set_c(if rs > 32 { 0 } else { d & 1 });
                    cpu.core.gprs[rd] = 0;
                }
            }
            cur += 1;
            let r = cpu.core.gprs[rd];
            cpu.t_nz(r);
        }
        3 => {
            // LSR2
            let rs = n & 0xFF;
            if rs != 0 {
                if rs < 32 {
                    cpu.set_c((d >> (rs - 1)) & 1);
                    cpu.core.gprs[rd] = d >> rs;
                } else {
                    cpu.set_c(if rs > 32 { 0 } else { d >> 31 });
                    cpu.core.gprs[rd] = 0;
                }
            }
            cur += 1;
            let r = cpu.core.gprs[rd];
            cpu.t_nz(r);
        }
        4 => {
            // ASR2
            let rs = n & 0xFF;
            if rs != 0 {
                if rs < 32 {
                    cpu.set_c(((d as i32) >> (rs - 1)) as u32 & 1);
                    cpu.core.gprs[rd] = ((d as i32) >> rs) as u32;
                } else {
                    cpu.set_c(d >> 31);
                    cpu.core.gprs[rd] = if d >> 31 != 0 { 0xFFFF_FFFF } else { 0 };
                }
            }
            cur += 1;
            let r = cpu.core.gprs[rd];
            cpu.t_nz(r);
        }
        5 => {
            // ADC: THUMB_ADDITION_S(d, n, result)
            let r = d.wrapping_add(n).wrapping_add(cpu.c_flag());
            cpu.core.gprs[rd] = r;
            cpu.addition_s(d, n, r);
        }
        6 => {
            // SBC: THUMB_SUBTRACTION_CARRY_S, bits 27:24 kept
            let borrow = 1 - cpu.c_flag();
            let r = d.wrapping_sub(n).wrapping_sub(borrow);
            cpu.core.gprs[rd] = r;
            cpu.subtraction_carry_s(d, n, r, borrow);
        }
        7 => {
            // ROR
            let rs = n & 0xFF;
            if rs != 0 {
                let r4 = rs & 0x1F;
                if r4 > 0 {
                    cpu.set_c((d >> (r4 - 1)) & 1);
                    cpu.core.gprs[rd] = d.rotate_right(r4);
                } else {
                    cpu.set_c(d >> 31);
                }
            }
            cur += 1;
            let r = cpu.core.gprs[rd];
            cpu.t_nz(r);
        }
        8 => cpu.t_nz(d & n),
        9 => t_subtraction(cpu, rd, 0, n),
        10 => cpu.subtraction_s(d, n, d.wrapping_sub(n)),
        11 => cpu.addition_s(d, n, d.wrapping_add(n)),
        12 => {
            let r = d | n;
            cpu.core.gprs[rd] = r;
            cpu.t_nz(r);
        }
        13 => {
            // MUL: N and Z; C stays (mGBA's THUMB_NEUTRAL_S)
            cur = cur.wrapping_add(smul_wait(d, 0));
            let r = d.wrapping_mul(n);
            cpu.core.gprs[rd] = r;
            cpu.t_nz(r);
            cur = cur.wrapping_add(cpu.data_cycles_16());
        }
        14 => {
            let r = d & !n;
            cpu.core.gprs[rd] = r;
            cpu.t_nz(r);
        }
        _ => {
            let r = !n;
            cpu.core.gprs[rd] = r;
            cpu.t_nz(r);
        }
    }
    cur
}

// --- format 5: high registers and BX ----------------------------------------------------------------------------

fn add4<V: CoreVariant, B: MgbaBus, const H1: bool, const H2: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    bus: &mut B,
    op: u32,
) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rd = (op & 7) as usize | if H1 { 8 } else { 0 };
    let rm = ((op >> 3) & 7) as usize | if H2 { 8 } else { 0 };
    cpu.core.gprs[rd] = cpu.core.gprs[rd].wrapping_add(cpu.core.gprs[rm]);
    if rd == PC {
        cur.wrapping_add(cpu.thumb_write_pc(bus))
    } else {
        cur
    }
}

fn cmp3<V: CoreVariant, B: MgbaBus, const H1: bool, const H2: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    _bus: &mut B,
    op: u32,
) -> i32 {
    let rd = (op & 7) as usize | if H1 { 8 } else { 0 };
    let rm = ((op >> 3) & 7) as usize | if H2 { 8 } else { 0 };
    let (d, m) = (cpu.core.gprs[rd], cpu.core.gprs[rm]);
    cpu.subtraction_s(d, m, d.wrapping_sub(m));
    cpu.prefetch_cycles_16()
}

fn mov3<V: CoreVariant, B: MgbaBus, const H1: bool, const H2: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    bus: &mut B,
    op: u32,
) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rd = (op & 7) as usize | if H1 { 8 } else { 0 };
    let rm = ((op >> 3) & 7) as usize | if H2 { 8 } else { 0 };
    cpu.core.gprs[rd] = cpu.core.gprs[rm];
    if rd == PC {
        cur.wrapping_add(cpu.thumb_write_pc(bus))
    } else {
        cur
    }
}

fn bx<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rm = ((op >> 3) & 0xF) as usize;
    let target = cpu.core.gprs[rm];
    cpu.set_exec_mode(target & 1 != 0);
    cpu.core.gprs[PC] = target & 0xFFFF_FFFE;
    cur.wrapping_add(cpu.write_pc(bus))
}

// --- loads and stores: the prefetch and `N16 - S16` (`THUMB_LOAD_POST_BODY`, `THUMB_STORE_POST_BODY`) ----------

fn ldr3<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rd = ((op >> 8) & 7) as usize;
    let a = (cpu.core.gprs[PC] & 0xFFFF_FFFC).wrapping_add((op & 0xFF) << 2);
    cpu.core.gprs[rd] = cpu.load32(bus, a);
    cur.wrapping_add(cpu.data_cycles_16())
}

fn ldr4<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rd = ((op >> 8) & 7) as usize;
    let a = cpu.core.gprs[SP].wrapping_add((op & 0xFF) << 2);
    cpu.core.gprs[rd] = cpu.load32_rotated(bus, a);
    cur.wrapping_add(cpu.data_cycles_16())
}

fn str3<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rd = ((op >> 8) & 7) as usize;
    let a = cpu.core.gprs[SP].wrapping_add((op & 0xFF) << 2);
    cpu.store32(bus, a, cpu.core.gprs[rd]);
    cur.wrapping_add(cpu.data_cycles_16())
}

fn add5<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let rd = ((op >> 8) & 7) as usize;
    cpu.core.gprs[rd] = (cpu.core.gprs[PC] & 0xFFFF_FFFC).wrapping_add((op & 0xFF) << 2);
    cpu.prefetch_cycles_16()
}

fn add6<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let rd = ((op >> 8) & 7) as usize;
    cpu.core.gprs[rd] = cpu.core.gprs[SP].wrapping_add((op & 0xFF) << 2);
    cpu.prefetch_cycles_16()
}

/// Format 7 and 8: `[Rn, Rm]` (`OP` 0 STR, 1 STRH, 2 STRB, 3 LDRSB, 4 LDR, 5 LDRH, 6 LDRB, 7 LDRSH).
fn ldst_reg<V: CoreVariant, B: MgbaBus, const OP: u8>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rm = ((op >> 6) & 7) as usize;
    let rd = (op & 7) as usize;
    let rn = ((op >> 3) & 7) as usize;
    let a = cpu.core.gprs[rn].wrapping_add(cpu.core.gprs[rm]);
    match OP {
        0 => cpu.store32(bus, a, cpu.core.gprs[rd]),
        1 => cpu.store16(bus, a, cpu.core.gprs[rd]),
        2 => cpu.store8(bus, a, cpu.core.gprs[rd]),
        3 => cpu.core.gprs[rd] = cpu.load8(bus, a) as u8 as i8 as i32 as u32,
        4 => cpu.core.gprs[rd] = cpu.load32_rotated(bus, a),
        5 => cpu.core.gprs[rd] = cpu.load16(bus, a),
        6 => cpu.core.gprs[rd] = cpu.load8(bus, a),
        _ => {
            let h = cpu.load16(bus, a);
            cpu.core.gprs[rd] = if a & 1 != 0 {
                h as u8 as i8 as i32 as u32
            } else {
                h as u16 as i16 as i32 as u32
            };
        }
    }
    cur.wrapping_add(cpu.data_cycles_16())
}

/// Formats 9 and 10: `[Rn, #imm5 * scale]` (`OP` 0 STR1, 1 LDR1, 2 STRB1, 3 LDRB1, 4 STRH1, 5 LDRH1).
fn ldst_imm<V: CoreVariant, B: MgbaBus, const OP: u8>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let imm = (op >> 6) & 0x1F;
    let rd = (op & 7) as usize;
    let rm = ((op >> 3) & 7) as usize;
    let base = cpu.core.gprs[rm];
    match OP {
        0 => cpu.store32(bus, base.wrapping_add(imm * 4), cpu.core.gprs[rd]),
        1 => cpu.core.gprs[rd] = cpu.load32_rotated(bus, base.wrapping_add(imm * 4)),
        2 => cpu.store8(bus, base.wrapping_add(imm), cpu.core.gprs[rd]),
        3 => cpu.core.gprs[rd] = cpu.load8(bus, base.wrapping_add(imm)),
        4 => cpu.store16(bus, base.wrapping_add(imm * 2), cpu.core.gprs[rd]),
        _ => cpu.core.gprs[rd] = cpu.load16(bus, base.wrapping_add(imm * 2)),
    }
    cur.wrapping_add(cpu.data_cycles_16())
}

// --- the stack and the block transfers --------------------------------------------------------------------------

fn add7<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    cpu.core.gprs[SP] = cpu.core.gprs[SP].wrapping_add((op & 0x7F) << 2);
    cpu.prefetch_cycles_16()
}

fn sub4<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    cpu.core.gprs[SP] = cpu.core.gprs[SP].wrapping_sub((op & 0x7F) << 2);
    cpu.prefetch_cycles_16()
}

/// LDMIA: `N16 − S16`, then an empty list's refill, then the writeback.
fn ldmia<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let mut cur = cpu.prefetch_cycles_16();
    let rn = ((op >> 8) & 7) as usize;
    let rs = op & 0xFF;
    let base = cpu.core.gprs[rn];
    let address = cpu.load_multiple(bus, base, rs, BlockDir::Ia, Some(rn));
    cur = cur.wrapping_add(cpu.data_cycles_16());
    if rs == 0 {
        cur = cur.wrapping_add(cpu.thumb_write_pc(bus));
    }
    if (1 << rn) & rs == 0 {
        cpu.core.gprs[rn] = address;
    }
    cur
}

fn stmia<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let rn = ((op >> 8) & 7) as usize;
    let rs = op & 0xFF;
    let base = cpu.core.gprs[rn];
    let address = cpu.store_multiple(bus, base, rs, BlockDir::Ia, Some(rn));
    let cur = cur.wrapping_add(cpu.data_cycles_16());
    cpu.core.gprs[rn] = address;
    cur
}

/// POP: `N16 − S16`, SP, then the refill (always with R15 in the list; with an empty list, the delta).
fn pop<V: CoreVariant, B: MgbaBus, const R: bool>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let mut rs = op & 0xFF;
    let base = cpu.core.gprs[SP];
    if R {
        rs |= 1 << PC;
    }
    let address = cpu.load_multiple(bus, base, rs, BlockDir::Ia, Some(SP));
    let cur = cur.wrapping_add(cpu.data_cycles_16());
    cpu.core.gprs[SP] = address;
    if R || rs == 0 {
        cur.wrapping_add(cpu.thumb_write_pc(bus))
    } else {
        cur
    }
}

fn push<V: CoreVariant, B: MgbaBus, const R: bool>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let mut rs = op & 0xFF;
    let base = cpu.core.gprs[SP];
    if R {
        rs |= 1 << LR;
    }
    let address = cpu.store_multiple(bus, base, rs, BlockDir::Db, Some(SP));
    let cur = cur.wrapping_add(cpu.data_cycles_16());
    cpu.core.gprs[SP] = address;
    cur
}

// --- branches ---------------------------------------------------------------------------------------------------

fn bcond<V: CoreVariant, B: MgbaBus, const COND: u8>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    if ngfxe_isa_arm::cond::passes(u32::from(COND), cpu.core.cpsr) {
        let imm = ((op as u8 as i8 as i32) << 1) as u32;
        cpu.core.gprs[PC] = cpu.core.gprs[PC].wrapping_add(imm);
        cur.wrapping_add(cpu.thumb_write_pc(bus))
    } else {
        cur
    }
}

fn b<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let imm = ((((op & 0x7FF) << 5) as u16 as i16 as i32) >> 4) as u32;
    cpu.core.gprs[PC] = cpu.core.gprs[PC].wrapping_add(imm);
    cur.wrapping_add(cpu.thumb_write_pc(bus))
}

fn bl1<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let imm = ((((op & 0x7FF) << 5) as u16 as i16 as i32) << 7) as u32;
    cpu.core.gprs[LR] = cpu.core.gprs[PC].wrapping_add(imm);
    cpu.prefetch_cycles_16()
}

fn bl2<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    let imm = (op & 0x7FF) << 1;
    let pc = cpu.core.gprs[PC];
    cpu.core.gprs[PC] = cpu.core.gprs[LR].wrapping_add(imm);
    cpu.core.gprs[LR] = pc.wrapping_sub(1);
    cur.wrapping_add(cpu.thumb_write_pc(bus))
}

/// SWI: taken by the binding (the entry's refill counted there); the prefetch at the window it ran in.
fn swi<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    cpu.swi_take(bus, op & 0xFF, true);
    cur
}

/// BKPT: mGBA zeroes its `currentCycles` after the hook.
fn bkpt<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, _op: u32) -> i32 {
    cpu.bkpt_take(bus);
    0
}

/// An undefined slot (BLX(2), the `1101 1110` slot, the BLX suffix, …).
pub(crate) fn ill<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_16();
    cpu.hit_illegal(bus, op);
    cur
}

// --- the table --------------------------------------------------------------------------------------------------

macro_rules! f {
    ($e:expr) => {
        $e as Handler<V, B>
    };
}

fn hi_fn<V: CoreVariant, B: MgbaBus>(kind: u8, h1: bool, h2: bool) -> Handler<V, B> {
    macro_rules! hh {
        ($g:ident) => {
            match (h1, h2) {
                (false, false) => f!($g::<V, B, false, false>),
                (false, true) => f!($g::<V, B, false, true>),
                (true, false) => f!($g::<V, B, true, false>),
                (true, true) => f!($g::<V, B, true, true>),
            }
        };
    }
    match kind {
        0 => hh!(add4),
        1 => hh!(cmp3),
        _ => hh!(mov3),
    }
}

fn alu_fn<V: CoreVariant, B: MgbaBus>(op: ThumbAluOp) -> Handler<V, B> {
    match op {
        ThumbAluOp::And => f!(alu::<V, B, 0>),
        ThumbAluOp::Eor => f!(alu::<V, B, 1>),
        ThumbAluOp::Lsl => f!(alu::<V, B, 2>),
        ThumbAluOp::Lsr => f!(alu::<V, B, 3>),
        ThumbAluOp::Asr => f!(alu::<V, B, 4>),
        ThumbAluOp::Adc => f!(alu::<V, B, 5>),
        ThumbAluOp::Sbc => f!(alu::<V, B, 6>),
        ThumbAluOp::Ror => f!(alu::<V, B, 7>),
        ThumbAluOp::Tst => f!(alu::<V, B, 8>),
        ThumbAluOp::Neg => f!(alu::<V, B, 9>),
        ThumbAluOp::Cmp => f!(alu::<V, B, 10>),
        ThumbAluOp::Cmn => f!(alu::<V, B, 11>),
        ThumbAluOp::Orr => f!(alu::<V, B, 12>),
        ThumbAluOp::Mul => f!(alu::<V, B, 13>),
        ThumbAluOp::Bic => f!(alu::<V, B, 14>),
        ThumbAluOp::Mvn => f!(alu::<V, B, 15>),
    }
}

fn bcond_fn<V: CoreVariant, B: MgbaBus>(c: u8) -> Handler<V, B> {
    match c {
        0 => f!(bcond::<V, B, 0>),
        1 => f!(bcond::<V, B, 1>),
        2 => f!(bcond::<V, B, 2>),
        3 => f!(bcond::<V, B, 3>),
        4 => f!(bcond::<V, B, 4>),
        5 => f!(bcond::<V, B, 5>),
        6 => f!(bcond::<V, B, 6>),
        7 => f!(bcond::<V, B, 7>),
        8 => f!(bcond::<V, B, 8>),
        9 => f!(bcond::<V, B, 9>),
        10 => f!(bcond::<V, B, 10>),
        11 => f!(bcond::<V, B, 11>),
        12 => f!(bcond::<V, B, 12>),
        _ => f!(bcond::<V, B, 13>),
    }
}

/// The handler of a class.
pub(crate) fn handler<V: CoreVariant, B: MgbaBus>(class: ThumbClass) -> Handler<V, B> {
    match class {
        ThumbClass::Lsl1 => f!(lsl1::<V, B>),
        ThumbClass::Lsr1 => f!(lsr1::<V, B>),
        ThumbClass::Asr1 => f!(asr1::<V, B>),
        ThumbClass::Add3 => f!(add3::<V, B>),
        ThumbClass::Sub3 => f!(sub3::<V, B>),
        ThumbClass::Add1 => f!(add1::<V, B>),
        ThumbClass::Sub1 => f!(sub1::<V, B>),
        ThumbClass::Mov1 => f!(mov1::<V, B>),
        ThumbClass::Cmp1 => f!(cmp1::<V, B>),
        ThumbClass::Add2 => f!(add2::<V, B>),
        ThumbClass::Sub2 => f!(sub2::<V, B>),
        ThumbClass::Alu(op) => alu_fn(op),
        ThumbClass::Add4 { h1, h2 } => hi_fn(0, h1, h2),
        ThumbClass::Cmp3 { h1, h2 } => hi_fn(1, h1, h2),
        ThumbClass::Mov3 { h1, h2 } => hi_fn(2, h1, h2),
        ThumbClass::Bx => f!(bx::<V, B>),
        ThumbClass::Ldr3 => f!(ldr3::<V, B>),
        ThumbClass::Str2 => f!(ldst_reg::<V, B, 0>),
        ThumbClass::Strh2 => f!(ldst_reg::<V, B, 1>),
        ThumbClass::Strb2 => f!(ldst_reg::<V, B, 2>),
        ThumbClass::Ldrsb => f!(ldst_reg::<V, B, 3>),
        ThumbClass::Ldr2 => f!(ldst_reg::<V, B, 4>),
        ThumbClass::Ldrh2 => f!(ldst_reg::<V, B, 5>),
        ThumbClass::Ldrb2 => f!(ldst_reg::<V, B, 6>),
        ThumbClass::Ldrsh => f!(ldst_reg::<V, B, 7>),
        ThumbClass::Str1 => f!(ldst_imm::<V, B, 0>),
        ThumbClass::Ldr1 => f!(ldst_imm::<V, B, 1>),
        ThumbClass::Strb1 => f!(ldst_imm::<V, B, 2>),
        ThumbClass::Ldrb1 => f!(ldst_imm::<V, B, 3>),
        ThumbClass::Strh1 => f!(ldst_imm::<V, B, 4>),
        ThumbClass::Ldrh1 => f!(ldst_imm::<V, B, 5>),
        ThumbClass::Str3 => f!(str3::<V, B>),
        ThumbClass::Ldr4 => f!(ldr4::<V, B>),
        ThumbClass::Add5 => f!(add5::<V, B>),
        ThumbClass::Add6 => f!(add6::<V, B>),
        ThumbClass::Add7 => f!(add7::<V, B>),
        ThumbClass::Sub4 => f!(sub4::<V, B>),
        ThumbClass::Push => f!(push::<V, B, false>),
        ThumbClass::PushR => f!(push::<V, B, true>),
        ThumbClass::Pop => f!(pop::<V, B, false>),
        ThumbClass::PopR => f!(pop::<V, B, true>),
        ThumbClass::Bkpt => f!(bkpt::<V, B>),
        ThumbClass::Stmia => f!(stmia::<V, B>),
        ThumbClass::Ldmia => f!(ldmia::<V, B>),
        ThumbClass::Bcond(c) => bcond_fn(c),
        ThumbClass::Swi => f!(swi::<V, B>),
        ThumbClass::B => f!(b::<V, B>),
        ThumbClass::Bl1 => f!(bl1::<V, B>),
        ThumbClass::Bl2 => f!(bl2::<V, B>),
        ThumbClass::Ill => f!(ill::<V, B>),
    }
}

/// Fills the 1,024-entry table from mGBA's classes.
pub(crate) fn build_table<V: CoreVariant, B: MgbaBus>(t: &mut [Handler<V, B>; 0x400]) {
    for (i, slot) in t.iter_mut().enumerate() {
        *slot = handler::<V, B>(ThumbClass::of_index(i as u16));
    }
}
