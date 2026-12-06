// SPDX-License-Identifier: MPL-2.0

//! The ARM instructions: a port of mGBA's `isa-arm.c` (MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau) with the DCT-4
//! changes to it (`ARMWritePC` drops two bits; the unaligned-LDR rotate in the core; the STM base-in-list rule and the
//! empty list in the binding's block transfers, which go word by word through the bus).
//!
//! Every handler reproduces its mGBA counterpart's observable behaviour, the corners included (those of the
//! multiplies, MRS and MSR are on their handlers): an R15 operand of a register-shifted operand reads + 12;
//! `STR`/`STM` store R15 + 12; a data-processing instruction with S and Rd = R15 in a mode with an SPSR restores the
//! CPSR, the test opcodes too; a PC written by `MRS`/`SWP` or an LDM/STM writeback is not refilled. The shifter
//! computes `shifterOperand` and `shifterCarryOut` in every data-processing instruction, S or not, with mGBA's values.
//!
//! Every handler returns its `currentCycles` as mGBA's `DEFINE_INSTRUCTION_ARM` accumulates it: the prefetch
//! `1 + S32`, a data access's `N32 − S32`, a multiplier's wait, each pipeline refill's `2 + N + S` at the new window,
//! and a register-specified shift's 1 (which mGBA adds to `cycles` itself). An exception entry adds its refill to
//! `cycles` as it enters, as `ARMRaiseSWI`/`ARMRaiseUndefined` do.

use ngfxe_isa_arm::arm::{AluOp, ArmClass, BlockDir, HalfOp, MulOp, Operand2, Shift, WordOffset, WordOp};

use crate::mgba::MgbaBus;
use crate::mgba::cpu::{Arm7tdmi, Handler};
use crate::regs::{LR, PC, mode, mode_has_spsr, psr};
use crate::variant::CoreVariant;

const PSR_USER_MASK: u32 = 0xF000_0000;
const PSR_PRIV_MASK: u32 = 0x0000_00CF;
const PSR_STATE_MASK: u32 = 0x0000_0020;

/// N, Z, C (M ≥ N unsigned) and V of `d = m − n` as `_subtractionS` sets them, in bits 31:28.
#[inline(always)]
pub(crate) const fn subtraction_flags(m: u32, n: u32, d: u32) -> u32 {
    let c = (m >= n) as u32;
    let v = (((m ^ n) >> 31) != 0 && ((m ^ d) >> 31) != 0) as u32;
    (d & psr::N) | (((d == 0) as u32) << 30) | (c << 29) | (v << 28)
}

/// `ARM_SIGN` of a signed value: −1 or 0.
#[inline(always)]
const fn sign_i(v: u32) -> i32 {
    (v as i32) >> 31
}

/// `ARM_WAIT_SMUL(R, WAIT)`'s wait: 1–4 by how many of the multiplier's top bytes are all zeros or all ones.
#[inline(always)]
pub(crate) const fn smul_wait(r: u32, wait: i32) -> i32 {
    wait + if r & 0xFFFF_FF00 == 0xFFFF_FF00 || r & 0xFFFF_FF00 == 0 {
        1
    } else if r & 0xFFFF_0000 == 0xFFFF_0000 || r & 0xFFFF_0000 == 0 {
        2
    } else if r & 0xFF00_0000 == 0xFF00_0000 || r & 0xFF00_0000 == 0 {
        3
    } else {
        4
    }
}

/// `ARM_WAIT_UMUL(R, WAIT)`'s wait: 1–4 by how many of the multiplier's top bytes are zero.
#[inline(always)]
const fn umul_wait(r: u32, wait: i32) -> i32 {
    wait + if r & 0xFFFF_FF00 == 0 {
        1
    } else if r & 0xFFFF_0000 == 0 {
        2
    } else if r & 0xFF00_0000 == 0 {
        3
    } else {
        4
    }
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// CPSR.C as 0 or 1.
    #[inline(always)]
    pub(crate) fn c_flag(&self) -> u32 {
        (self.core.cpsr >> 29) & 1
    }

    // --- addressing mode 1: the shifter (isa-arm.c `_shiftLSL` … `_immediate`) ----------------------------------

    #[inline(always)]
    fn shift_lsl(&mut self, op: u32) -> u32 {
        let rm = (op & 0xF) as usize;
        let c = self.c_flag() as i32;
        if op & 0x10 != 0 {
            let rs = ((op >> 8) & 0xF) as usize;
            let mut v = self.core.gprs[rm];
            if rm == PC {
                v = v.wrapping_add(4);
            }
            let shift = self.core.gprs[rs] & 0xFF;
            if shift == 0 {
                self.core.shifter_carry_out = c;
                v
            } else if shift < 32 {
                self.core.shifter_carry_out = ((v >> (32 - shift)) & 1) as i32;
                v << shift
            } else if shift == 32 {
                self.core.shifter_carry_out = (v & 1) as i32;
                0
            } else {
                self.core.shifter_carry_out = 0;
                0
            }
        } else {
            let imm = (op >> 7) & 0x1F;
            let v = self.core.gprs[rm];
            if imm == 0 {
                self.core.shifter_carry_out = c;
                v
            } else {
                self.core.shifter_carry_out = ((v >> (32 - imm)) & 1) as i32;
                v << imm
            }
        }
    }

    #[inline(always)]
    fn shift_lsr(&mut self, op: u32) -> u32 {
        let rm = (op & 0xF) as usize;
        let c = self.c_flag() as i32;
        if op & 0x10 != 0 {
            let rs = ((op >> 8) & 0xF) as usize;
            let mut v = self.core.gprs[rm];
            if rm == PC {
                v = v.wrapping_add(4);
            }
            let shift = self.core.gprs[rs] & 0xFF;
            if shift == 0 {
                self.core.shifter_carry_out = c;
                v
            } else if shift < 32 {
                self.core.shifter_carry_out = ((v >> (shift - 1)) & 1) as i32;
                v >> shift
            } else if shift == 32 {
                self.core.shifter_carry_out = (v >> 31) as i32;
                0
            } else {
                self.core.shifter_carry_out = 0;
                0
            }
        } else {
            let imm = (op >> 7) & 0x1F;
            let v = self.core.gprs[rm];
            if imm != 0 {
                self.core.shifter_carry_out = ((v >> (imm - 1)) & 1) as i32;
                v >> imm
            } else {
                self.core.shifter_carry_out = sign_i(v);
                0
            }
        }
    }

    #[inline(always)]
    fn shift_asr(&mut self, op: u32) -> u32 {
        let rm = (op & 0xF) as usize;
        let c = self.c_flag() as i32;
        if op & 0x10 != 0 {
            let rs = ((op >> 8) & 0xF) as usize;
            let mut v = self.core.gprs[rm];
            if rm == PC {
                v = v.wrapping_add(4);
            }
            let shift = self.core.gprs[rs] & 0xFF;
            if shift == 0 {
                self.core.shifter_carry_out = c;
                v
            } else if shift < 32 {
                self.core.shifter_carry_out = ((v as i32) >> (shift - 1)) & 1;
                ((v as i32) >> shift) as u32
            } else if self.core.gprs[rm] >> 31 != 0 {
                // mGBA tests the register, not the +4 value
                self.core.shifter_carry_out = 1;
                0xFFFF_FFFF
            } else {
                self.core.shifter_carry_out = 0;
                0
            }
        } else {
            let imm = (op >> 7) & 0x1F;
            let v = self.core.gprs[rm];
            if imm != 0 {
                self.core.shifter_carry_out = ((v as i32) >> (imm - 1)) & 1;
                ((v as i32) >> imm) as u32
            } else {
                let s = sign_i(v);
                self.core.shifter_carry_out = s;
                s as u32
            }
        }
    }

    #[inline(always)]
    fn shift_ror(&mut self, op: u32) -> u32 {
        let rm = (op & 0xF) as usize;
        let c = self.c_flag();
        if op & 0x10 != 0 {
            let rs = ((op >> 8) & 0xF) as usize;
            let mut v = self.core.gprs[rm];
            if rm == PC {
                v = v.wrapping_add(4);
            }
            let shift = self.core.gprs[rs] & 0xFF;
            let rotate = shift & 0x1F;
            if shift == 0 {
                self.core.shifter_carry_out = c as i32;
                v
            } else if rotate != 0 {
                self.core.shifter_carry_out = ((v >> (rotate - 1)) & 1) as i32;
                v.rotate_right(rotate)
            } else {
                self.core.shifter_carry_out = sign_i(v);
                v
            }
        } else {
            let imm = (op >> 7) & 0x1F;
            let v = self.core.gprs[rm];
            if imm != 0 {
                self.core.shifter_carry_out = ((v >> (imm - 1)) & 1) as i32;
                v.rotate_right(imm)
            } else {
                // RRX
                self.core.shifter_carry_out = (v & 1) as i32;
                (c << 31) | (v >> 1)
            }
        }
    }

    #[inline(always)]
    fn shift_imm(&mut self, op: u32) -> u32 {
        let rotate = (op & 0xF00) >> 7;
        let imm = op & 0xFF;
        if rotate == 0 {
            self.core.shifter_carry_out = self.c_flag() as i32;
            imm
        } else {
            let v = imm.rotate_right(rotate);
            self.core.shifter_carry_out = sign_i(v);
            v
        }
    }

    #[inline(always)]
    fn shifter<const SH: u8>(&mut self, op: u32) -> u32 {
        match SH {
            0 => self.shift_lsl(op),
            1 => self.shift_lsr(op),
            2 => self.shift_asr(op),
            3 => self.shift_ror(op),
            _ => self.shift_imm(op),
        }
    }

    // --- the flag setters (`_additionS`, `_subtractionS`, `_neutralS`, `ARM_SUBTRACTION_CARRY_S`) ---------------

    /// `_additionS` (and Thumb's `THUMB_ADDITION_S`): clears bits 31:24 (`cpsr.flags = 0`), then N, Z, C, V.
    #[inline(always)]
    pub(crate) fn addition_s(&mut self, m: u32, n: u32, d: u32) {
        let c = u32::from((m >> 31) + (n >> 31) > (d >> 31));
        let v = u32::from(((m ^ n) >> 31) == 0 && ((m ^ d) >> 31) != 0);
        self.core.cpsr =
            (self.core.cpsr & 0x00FF_FFFF) | (d & psr::N) | (u32::from(d == 0) << 30) | (c << 29) | (v << 28);
    }

    /// `_subtractionS` (and Thumb's `THUMB_SUBTRACTION_S`): clears bits 31:24, then N, Z, C (M ≥ N unsigned), V.
    #[inline(always)]
    pub(crate) fn subtraction_s(&mut self, m: u32, n: u32, d: u32) {
        self.core.cpsr = (self.core.cpsr & 0x00FF_FFFF) | subtraction_flags(m, n, d);
    }

    /// `ARM_SUBTRACTION_CARRY_S`'s flags: N, Z, C (M ≥ N + borrow, 64-bit), V; bits 27:24 kept.
    #[inline(always)]
    pub(crate) fn subtraction_carry_s(&mut self, m: u32, n: u32, d: u32, borrow: u32) {
        let c = u32::from(u64::from(m) >= u64::from(n) + u64::from(borrow));
        let v = u32::from(((m ^ n) >> 31) != 0 && ((m ^ d) >> 31) != 0);
        self.core.cpsr = (self.core.cpsr & !(psr::N | psr::Z | psr::C | psr::V))
            | (d & psr::N)
            | (u32::from(d == 0) << 30)
            | (c << 29)
            | (v << 28);
    }

    /// `_neutralS`: N, Z, and C := `shifterCarryOut` (its low bit, as the 1-bit field takes it).
    #[inline(always)]
    pub(crate) fn neutral_s(&mut self, d: u32) {
        let c = (self.core.shifter_carry_out as u32) & 1;
        self.core.cpsr =
            (self.core.cpsr & !(psr::N | psr::Z | psr::C)) | (d & psr::N) | (u32::from(d == 0) << 30) | (c << 29);
    }

    /// N and Z only (`THUMB_NEUTRAL_S`, `ARM_NEUTRAL_HI_S`).
    #[inline(always)]
    pub(crate) fn set_nz(&mut self, n_bit: u32, zero: bool) {
        self.core.cpsr = (self.core.cpsr & !(psr::N | psr::Z)) | (n_bit & psr::N) | (u32::from(zero) << 30);
    }

    /// The S-body guard of every `ARM_*_S` macro: Rd = R15 in a mode with an SPSR restores the CPSR from it.
    #[inline(always)]
    fn s_restores(&mut self, rd: usize) -> bool {
        if rd == PC && mode_has_spsr(self.core.cpsr & psr::MODE) {
            self.core.cpsr = self.core.spsr;
            self.read_cpsr();
            true
        } else {
            false
        }
    }

    /// Addressing modes 2 and 3's writeback (`ADDR_MODE_2_WRITEBACK`): an R15 base refills in ARM state; the
    /// refill's cycles.
    #[inline(always)]
    fn writeback(&mut self, bus: &mut B, rn: usize, v: u32) -> i32 {
        self.core.gprs[rn] = v;
        if rn == PC { self.arm_write_pc(bus) } else { 0 }
    }

    /// Addressing mode 2's register offset (`ADDR_MODE_2_LSL` …): `Rm, <shift> #imm`, evaluated when asked.
    #[inline(always)]
    fn mode2_offset<const OFF: u8>(&self, op: u32) -> u32 {
        let rm = self.core.gprs[(op & 0xF) as usize];
        let i = (op & 0xF80) >> 7;
        match OFF {
            0 => op & 0xFFF,
            1 => rm << i,
            2 => {
                if i != 0 {
                    rm >> i
                } else {
                    0
                }
            }
            3 => {
                if i != 0 {
                    ((rm as i32) >> i) as u32
                } else {
                    ((rm as i32) >> 31) as u32
                }
            }
            _ => {
                if i != 0 {
                    rm.rotate_right(i)
                } else {
                    (self.c_flag() << 31) | (rm >> 1)
                }
            }
        }
    }
}

// ----------------------------------------------------------------------------------------------------------------
// data processing

const AND: u8 = 0;
const EOR: u8 = 1;
const SUB: u8 = 2;
const RSB: u8 = 3;
const ADD: u8 = 4;
const ADC: u8 = 5;
const SBC: u8 = 6;
const RSC: u8 = 7;
const TST: u8 = 8;
const TEQ: u8 = 9;
const CMP: u8 = 10;
const CMN: u8 = 11;
const ORR: u8 = 12;
const MOV: u8 = 13;
const BIC: u8 = 14;
const MVN: u8 = 15;

/// `DEFINE_ALU_INSTRUCTION_EX_ARM`: the shifter, Rn (+ 4 more for R15 with a register-specified shift), the body,
/// the S body, the PC write.
fn alu<V: CoreVariant, B: MgbaBus, const OP: u8, const S: bool, const SH: u8>(
    cpu: &mut Arm7tdmi<V, B>,
    bus: &mut B,
    op: u32,
) -> i32 {
    let mut cur = cpu.prefetch_cycles_32();
    if SH != 4 && op & 0x10 != 0 {
        // a register-specified shift's `++cpu->cycles`, counted with the instruction. The order of the adds cannot
        // show: before the event hook after the step only `_ARMSetMode` (an S body restoring the CPSR) reads
        // `cycles`, and the hook overwrites its `nextEvent`
        cur += 1;
    }
    let so = cpu.shifter::<SH>(op);
    cpu.core.shifter_operand = so;
    let rd = ((op >> 12) & 0xF) as usize;
    let rn = ((op >> 16) & 0xF) as usize;
    let mut n = cpu.core.gprs[rn];
    if rn == PC && (op & 0x0200_0010) == 0x0000_0010 {
        n = n.wrapping_add(4);
    }
    match OP {
        AND | EOR | ORR | BIC | MOV | MVN => {
            let d = match OP {
                AND => n & so,
                EOR => n ^ so,
                ORR => n | so,
                BIC => n & !so,
                MOV => so,
                _ => !so,
            };
            cpu.core.gprs[rd] = d;
            if S && !cpu.s_restores(rd) {
                cpu.neutral_s(d);
            }
        }
        ADD | ADC => {
            let d = if OP == ADD {
                n.wrapping_add(so)
            } else {
                n.wrapping_add(so).wrapping_add(cpu.c_flag())
            };
            cpu.core.gprs[rd] = d;
            if S && !cpu.s_restores(rd) {
                cpu.addition_s(n, so, d);
            }
        }
        SUB | RSB => {
            let (m, nn) = if OP == SUB { (n, so) } else { (so, n) };
            let d = m.wrapping_sub(nn);
            cpu.core.gprs[rd] = d;
            if S && !cpu.s_restores(rd) {
                cpu.subtraction_s(m, nn, d);
            }
        }
        SBC | RSC => {
            let borrow = 1 - cpu.c_flag();
            let (m, nn) = if OP == SBC { (n, so) } else { (so, n) };
            let d = m.wrapping_sub(nn).wrapping_sub(borrow);
            cpu.core.gprs[rd] = d;
            if S && !cpu.s_restores(rd) {
                cpu.subtraction_carry_s(m, nn, d, borrow);
            }
        }
        TST | TEQ => {
            let out = if OP == TST { n & so } else { n ^ so };
            if !cpu.s_restores(rd) {
                cpu.neutral_s(out);
            }
        }
        CMP => {
            let out = n.wrapping_sub(so);
            if !cpu.s_restores(rd) {
                cpu.subtraction_s(n, so, out);
            }
        }
        _ => {
            // CMN
            let out = n.wrapping_add(so);
            if !cpu.s_restores(rd) {
                cpu.addition_s(n, so, out);
            }
        }
    }
    if (OP < TST || OP > CMN) && rd == PC {
        cur = cur.wrapping_add(cpu.write_pc(bus));
    }
    cur
}

// ----------------------------------------------------------------------------------------------------------------
// multiplies

/// `MUL`/`MLA` (`DEFINE_MULTIPLY_INSTRUCTION_EX_ARM` / `_2_EX_ARM`): nothing when Rd (or MLA's Rn) is R15;
/// with S, N and Z from the result and C := `shifterCarryOut`. The multiplier's wait (`ARM_WAIT_SMUL`, from Rs
/// before the write; MLA's one more) only when it runs; `N32 − S32` always.
fn mul<V: CoreVariant, B: MgbaBus, const ACC: bool, const S: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    _bus: &mut B,
    op: u32,
) -> i32 {
    let mut cur = cpu.prefetch_cycles_32();
    let rs = ((op >> 8) & 0xF) as usize;
    let rm = (op & 0xF) as usize;
    if ACC {
        let rn = ((op >> 12) & 0xF) as usize;
        let rd = ((op >> 16) & 0xF) as usize;
        if rd != PC && rn != PC {
            cur = cur.wrapping_add(smul_wait(cpu.core.gprs[rs], 1));
            let d = cpu.core.gprs[rm]
                .wrapping_mul(cpu.core.gprs[rs])
                .wrapping_add(cpu.core.gprs[rn]);
            cpu.core.gprs[rd] = d;
            if S {
                cpu.neutral_s(d);
            }
        }
    } else {
        let rd = ((op >> 16) & 0xF) as usize;
        if rd != PC {
            cur = cur.wrapping_add(smul_wait(cpu.core.gprs[rs], 0));
            let d = cpu.core.gprs[rm].wrapping_mul(cpu.core.gprs[rs]);
            cpu.core.gprs[rd] = d;
            if S {
                cpu.neutral_s(d);
            }
        }
    }
    cur.wrapping_add(cpu.data_cycles_32())
}

/// The long multiplies: nothing when RdLo or RdHi is R15; with S, N and Z only (`ARM_NEUTRAL_HI_S`), read back
/// from the registers after the writes (RdLo first, then RdHi). The wait: `ARM_WAIT_SMUL`/`_UMUL` of Rs, one more
/// (two for the accumulating forms); `N32 − S32` always.
fn mul_long<V: CoreVariant, B: MgbaBus, const SIGNED: bool, const ACC: bool, const S: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    _bus: &mut B,
    op: u32,
) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    let rd = ((op >> 12) & 0xF) as usize;
    let rd_hi = ((op >> 16) & 0xF) as usize;
    let rs = ((op >> 8) & 0xF) as usize;
    let rm = (op & 0xF) as usize;
    if rd_hi == PC || rd == PC {
        return cur.wrapping_add(cpu.data_cycles_32());
    }
    let extra = if ACC { 2 } else { 1 };
    let wait = if SIGNED {
        smul_wait(cpu.core.gprs[rs], extra)
    } else {
        umul_wait(cpu.core.gprs[rs], extra)
    };
    let cur = cur.wrapping_add(wait);
    let g = &mut cpu.core.gprs;
    let (lo, hi) = if SIGNED {
        let p = i64::from(g[rm] as i32) * i64::from(g[rs] as i32);
        if ACC {
            let d = p.wrapping_add(i64::from(g[rd]));
            let d_hi = g[rd_hi].wrapping_add((d >> 32) as u32);
            (d as u32, d_hi)
        } else {
            (p as u32, (p >> 32) as u32)
        }
    } else {
        let p = u64::from(g[rm]) * u64::from(g[rs]);
        if ACC {
            let d = p.wrapping_add(u64::from(g[rd]));
            let d_hi = g[rd_hi].wrapping_add((d >> 32) as u32);
            (d as u32, d_hi)
        } else {
            (p as u32, (p >> 32) as u32)
        }
    };
    g[rd] = lo;
    g[rd_hi] = hi;
    if S {
        let lo_now = cpu.core.gprs[rd];
        cpu.set_nz(hi, (hi | lo_now) == 0);
    }
    cur.wrapping_add(cpu.data_cycles_32())
}

// ----------------------------------------------------------------------------------------------------------------
// single transfers

const W_STR: u8 = 0;
const W_LDR: u8 = 1;
const W_STRB: u8 = 2;
const W_LDRB: u8 = 3;
const W_STRT: u8 = 4;
const W_LDRT: u8 = 5;
const W_STRBT: u8 = 6;
const W_LDRBT: u8 = 7;

/// `DEFINE_LOAD_STORE_INSTRUCTION_EX_ARM` for addressing mode 2: the address, the writeback (before a load,
/// after a store), the body; `N32 − S32` after the access (`ARM_LOAD_POST_BODY`, `ARM_STORE_POST_BODY`), at the
/// window a load's R15 writeback may already have moved.
fn word<V: CoreVariant, B: MgbaBus, const OP: u8, const OFF: u8, const P: bool, const U: bool, const W: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    bus: &mut B,
    op: u32,
) -> i32 {
    let mut cur = cpu.prefetch_cycles_32();
    let rn = ((op >> 16) & 0xF) as usize;
    let rd = ((op >> 12) & 0xF) as usize;
    let mut d = cpu.core.gprs[rd];
    if rd == PC {
        d = d.wrapping_add(4);
    }
    let load = OP & 1 == 1;
    let wb = !P || W;
    let address = if P {
        let off = cpu.mode2_offset::<OFF>(op);
        if U {
            cpu.core.gprs[rn].wrapping_add(off)
        } else {
            cpu.core.gprs[rn].wrapping_sub(off)
        }
    } else {
        cpu.core.gprs[rn]
    };
    if load && wb {
        cur = cur.wrapping_add(word_wb::<V, B, OFF, P, U>(cpu, bus, op, rn, address));
    }
    match OP {
        W_STR => cpu.store32(bus, address, d),
        W_STRB => cpu.store8(bus, address, d),
        W_LDR | W_LDRB => {
            let v = if OP == W_LDR {
                cpu.load32_rotated(bus, address)
            } else {
                cpu.load8(bus, address)
            };
            cpu.core.gprs[rd] = v;
        }
        W_STRT | W_STRBT => {
            let priv_mode = cpu.core.privilege_mode;
            let r = cpu.core.gprs[rd];
            cpu.set_privilege_mode(mode::USER);
            if OP == W_STRT {
                cpu.store32(bus, address, r);
            } else {
                cpu.store8(bus, address, r);
            }
            cpu.set_privilege_mode(priv_mode);
        }
        _ => {
            // LDRT, LDRBT
            let priv_mode = cpu.core.privilege_mode;
            cpu.set_privilege_mode(mode::USER);
            let r = if OP == W_LDRT {
                cpu.load32_rotated(bus, address)
            } else {
                cpu.load8(bus, address)
            };
            cpu.set_privilege_mode(priv_mode);
            cpu.core.gprs[rd] = r;
        }
    }
    cur = cur.wrapping_add(cpu.data_cycles_32());
    if load && rd == PC {
        cur = cur.wrapping_add(cpu.arm_write_pc(bus));
    }
    if !load && wb {
        cur = cur.wrapping_add(word_wb::<V, B, OFF, P, U>(cpu, bus, op, rn, address));
    }
    cur
}

/// The writeback of addressing mode 2: pre-indexed stores the address; post-indexed re-evaluates the offset now.
#[inline(always)]
fn word_wb<V: CoreVariant, B: MgbaBus, const OFF: u8, const P: bool, const U: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    bus: &mut B,
    op: u32,
    rn: usize,
    address: u32,
) -> i32 {
    let v = if P {
        address
    } else {
        let off = cpu.mode2_offset::<OFF>(op);
        if U {
            cpu.core.gprs[rn].wrapping_add(off)
        } else {
            cpu.core.gprs[rn].wrapping_sub(off)
        }
    };
    cpu.writeback(bus, rn, v)
}

const H_STRH: u8 = 0;
const H_LDRH: u8 = 1;
const H_LDRSB: u8 = 2;

/// Addressing mode 3 (`DEFINE_LOAD_STORE_MODE_3_INSTRUCTION_ARM`), its cycles as [`word`]'s.
fn half<V: CoreVariant, B: MgbaBus, const OP: u8, const IMM: bool, const P: bool, const U: bool, const W: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    bus: &mut B,
    op: u32,
) -> i32 {
    let mut cur = cpu.prefetch_cycles_32();
    let rn = ((op >> 16) & 0xF) as usize;
    let rd = ((op >> 12) & 0xF) as usize;
    let mut d = cpu.core.gprs[rd];
    if rd == PC {
        d = d.wrapping_add(4);
    }
    let load = OP != H_STRH;
    let wb = !P || W;
    let offset = |cpu: &Arm7tdmi<V, B>| {
        if IMM {
            ((op & 0xF00) >> 4) | (op & 0xF)
        } else {
            cpu.core.gprs[(op & 0xF) as usize]
        }
    };
    let address = if P {
        let off = offset(cpu);
        if U {
            cpu.core.gprs[rn].wrapping_add(off)
        } else {
            cpu.core.gprs[rn].wrapping_sub(off)
        }
    } else {
        cpu.core.gprs[rn]
    };
    let do_wb = |cpu: &mut Arm7tdmi<V, B>, bus: &mut B| {
        let v = if P {
            address
        } else {
            let off = offset(cpu);
            if U {
                cpu.core.gprs[rn].wrapping_add(off)
            } else {
                cpu.core.gprs[rn].wrapping_sub(off)
            }
        };
        cpu.writeback(bus, rn, v)
    };
    if load && wb {
        cur = cur.wrapping_add(do_wb(cpu, bus));
    }
    match OP {
        H_STRH => {
            cpu.store16(bus, address, d);
            cur = cur.wrapping_add(cpu.data_cycles_32());
        }
        _ => {
            let v = match OP {
                H_LDRH => cpu.load16(bus, address),
                H_LDRSB => cpu.load8(bus, address) as u8 as i8 as i32 as u32,
                _ => {
                    // LDRSH: an odd address sign-extends the low byte of what the bus returns
                    let h = cpu.load16(bus, address);
                    if address & 1 != 0 {
                        h as u8 as i8 as i32 as u32
                    } else {
                        h as u16 as i16 as i32 as u32
                    }
                }
            };
            cpu.core.gprs[rd] = v;
            cur = cur.wrapping_add(cpu.data_cycles_32());
            if rd == PC {
                cur = cur.wrapping_add(cpu.arm_write_pc(bus));
            }
        }
    }
    if !load && wb {
        cur = cur.wrapping_add(do_wb(cpu, bus));
    }
    cur
}

// ----------------------------------------------------------------------------------------------------------------
// block transfers

/// `DEFINE_LOAD_STORE_MULTIPLE_INSTRUCTION_EX_ARM`: the S pre-body (System mode around a user-bank transfer), the
/// transfer, the writeback (an LDM's base in its list is not written back), the S post-body (an LDM^ with R15 or an
/// empty list restores the CPSR), `N32 − S32`, the PC refill (the binding's transfers count no cycles).
fn block<V: CoreVariant, B: MgbaBus, const LOAD: bool, const S: bool, const DIR: u8, const W: bool>(
    cpu: &mut Arm7tdmi<V, B>,
    bus: &mut B,
    op: u32,
) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    let rn = ((op >> 16) & 0xF) as usize;
    let rs = op & 0xFFFF;
    let address = cpu.core.gprs[rn];
    let dir = BlockDir::from_index(DIR);
    let wb_rn = if W { Some(rn) } else { None };
    if LOAD {
        let user_bank = S && rs & 0x8000 == 0 && rs != 0;
        let saved = cpu.core.privilege_mode;
        if user_bank {
            cpu.set_privilege_mode(mode::SYSTEM);
        }
        let address = cpu.load_multiple(bus, address, rs, dir, wb_rn);
        if W && (1 << rn) & rs == 0 {
            cpu.core.gprs[rn] = address;
        }
        if S {
            if user_bank {
                cpu.set_privilege_mode(saved);
            } else if mode_has_spsr(cpu.core.cpsr & psr::MODE) {
                cpu.core.cpsr = cpu.core.spsr;
                cpu.read_cpsr();
            }
        }
        let cur = cur.wrapping_add(cpu.data_cycles_32());
        if rs & 0x8000 != 0 || rs == 0 {
            cur.wrapping_add(cpu.write_pc(bus))
        } else {
            cur
        }
    } else {
        let saved = cpu.core.privilege_mode;
        if S {
            cpu.set_privilege_mode(mode::SYSTEM);
        }
        let address = cpu.store_multiple(bus, address, rs, dir, wb_rn);
        if W {
            cpu.core.gprs[rn] = address;
        }
        if S {
            cpu.set_privilege_mode(saved);
        }
        cur.wrapping_add(cpu.data_cycles_32())
    }
}

// ----------------------------------------------------------------------------------------------------------------
// the rest

/// SWP/SWPB: the rotated read, then the write of Rm (R15 + 8), then Rd; the abort model may suppress the write. Costs
/// the prefetch alone (the binding's accesses count no cycles, and mGBA adds no `N − S` here).
fn swp<V: CoreVariant, B: MgbaBus, const BYTE: bool>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    let rm = (op & 0xF) as usize;
    let rd = ((op >> 12) & 0xF) as usize;
    let rn = ((op >> 16) & 0xF) as usize;
    let d = if BYTE {
        let d = cpu.load8(bus, cpu.core.gprs[rn]);
        cpu.store8(bus, cpu.core.gprs[rn], cpu.core.gprs[rm]);
        d
    } else {
        let d = cpu.load32_rotated(bus, cpu.core.gprs[rn]);
        cpu.store32(bus, cpu.core.gprs[rn], cpu.core.gprs[rm]);
        d
    };
    cpu.core.gprs[rd] = d;
    cur
}

/// B.
fn b<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    let offset = (((op << 8) as i32) >> 6) as u32;
    cpu.core.gprs[PC] = cpu.core.gprs[PC].wrapping_add(offset);
    cur.wrapping_add(cpu.arm_write_pc(bus))
}

/// BL.
fn bl<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    let immediate = ((op & 0x00FF_FFFF) << 8) as i32;
    cpu.core.gprs[LR] = cpu.core.gprs[PC].wrapping_sub(4);
    cpu.core.gprs[PC] = cpu.core.gprs[PC].wrapping_add((immediate >> 6) as u32);
    cur.wrapping_add(cpu.arm_write_pc(bus))
}

/// BX: the state from bit 0 first, then the PC.
fn bx<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    let rm = (op & 0xF) as usize;
    let target = cpu.core.gprs[rm];
    cpu.set_exec_mode(target & 1 != 0);
    cpu.core.gprs[PC] = target & 0xFFFF_FFFE;
    cur.wrapping_add(cpu.write_pc(bus))
}

/// SWI: taken by the binding (the entry's refill counted there); the prefetch at the window it ran in.
fn swi<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    cpu.swi_take(bus, op & 0x00FF_FFFF, false);
    cur
}

/// BKPT: an undefined instruction on ARMv4T; mGBA zeroes its `currentCycles` after the hook.
fn bkpt<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, _op: u32) -> i32 {
    cpu.bkpt_take(bus);
    0
}

/// An undefined slot, and every coprocessor instruction (no coprocessor is registered, so CP15 faults too).
pub(crate) fn ill<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    cpu.hit_illegal(bus, op);
    cur
}

/// MRS: the CPSR, or the current SPSR slot (0 in User/System unless something wrote bank 0's slot).
fn mrs<V: CoreVariant, B: MgbaBus, const SPSR: bool>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let rd = ((op >> 12) & 0xF) as usize;
    cpu.core.gprs[rd] = if SPSR { cpu.core.spsr } else { cpu.core.cpsr };
    cpu.prefetch_cycles_32()
}

/// The MSR operand.
#[inline(always)]
fn msr_operand<V: CoreVariant, B: MgbaBus, const IMM: bool>(cpu: &Arm7tdmi<V, B>, op: u32) -> u32 {
    if IMM {
        (op & 0xFF).rotate_right((op & 0xF00) >> 7)
    } else {
        cpu.core.gprs[(op & 0xF) as usize]
    }
}

/// MSR (CPSR): only the `c` and `f` fields, `0xF00000EF` of them; a mode change through `ARMSetPrivilegeMode` with
/// bit 4 forced; then `_ARMReadCPSR` and mGBA's pipeline fix-up (a switch to Thumb runs a NOP next; ARM refetches).
fn msr<V: CoreVariant, B: MgbaBus, const IMM: bool>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B, op: u32) -> i32 {
    let cur = cpu.prefetch_cycles_32();
    let c = op & 0x0001_0000 != 0;
    let f = op & 0x0008_0000 != 0;
    let operand = msr_operand::<V, B, IMM>(cpu, op);
    let mask = (if c { 0x0000_00FF } else { 0 }) | (if f { 0xFF00_0000 } else { 0 });
    if mask & PSR_USER_MASK != 0 {
        cpu.core.cpsr = (cpu.core.cpsr & !PSR_USER_MASK) | (operand & PSR_USER_MASK);
    }
    if mask & PSR_STATE_MASK != 0 {
        cpu.core.cpsr = (cpu.core.cpsr & !PSR_STATE_MASK) | (operand & PSR_STATE_MASK);
    }
    if cpu.core.privilege_mode != mode::USER && mask & PSR_PRIV_MASK != 0 {
        cpu.set_privilege_mode((operand & 0xF) | 0x10);
        cpu.core.cpsr = (cpu.core.cpsr & !PSR_PRIV_MASK) | (operand & PSR_PRIV_MASK);
    }
    msr_tail(cpu, bus);
    cur
}

/// `_ARMReadCPSR` and the pipeline fix-up after an MSR to the CPSR.
#[inline(always)]
fn msr_tail<V: CoreVariant, B: MgbaBus>(cpu: &mut Arm7tdmi<V, B>, bus: &mut B) {
    cpu.read_cpsr();
    if cpu.core.thumb {
        cpu.core.prefetch[0] = 0x46C0; // nop
        cpu.core.prefetch[1] &= 0xFFFF;
        cpu.core.gprs[PC] = cpu.core.gprs[PC].wrapping_add(2);
    } else {
        let pc = cpu.core.gprs[PC];
        let m = cpu.win.mask;
        cpu.core.prefetch[0] = cpu.fetch32(bus, pc.wrapping_sub(4) & m);
        cpu.core.prefetch[1] = cpu.fetch32(bus, pc & m);
    }
}

/// MSR (SPSR): `0xF00000EF` of the `c`/`f` fields, bit 4 forced.
fn msr_spsr<V: CoreVariant, B: MgbaBus, const IMM: bool>(cpu: &mut Arm7tdmi<V, B>, _bus: &mut B, op: u32) -> i32 {
    let c = op & 0x0001_0000 != 0;
    let f = op & 0x0008_0000 != 0;
    let operand = msr_operand::<V, B, IMM>(cpu, op);
    let mut mask = (if c { 0x0000_00FF } else { 0 }) | (if f { 0xFF00_0000 } else { 0 });
    mask &= PSR_USER_MASK | PSR_PRIV_MASK | PSR_STATE_MASK;
    cpu.core.spsr = (cpu.core.spsr & !mask) | (operand & mask) | 0x10;
    cpu.prefetch_cycles_32()
}

// ----------------------------------------------------------------------------------------------------------------
// the table

macro_rules! f {
    ($e:expr) => {
        $e as Handler<V, B>
    };
}

fn alu_fn<V: CoreVariant, B: MgbaBus>(op: AluOp, s: bool, operand: Operand2) -> Handler<V, B> {
    macro_rules! by_sh {
        ($o:expr, $s:expr) => {
            match operand {
                Operand2::Reg(Shift::Lsl) => f!(alu::<V, B, $o, $s, 0>),
                Operand2::Reg(Shift::Lsr) => f!(alu::<V, B, $o, $s, 1>),
                Operand2::Reg(Shift::Asr) => f!(alu::<V, B, $o, $s, 2>),
                Operand2::Reg(Shift::Ror) => f!(alu::<V, B, $o, $s, 3>),
                Operand2::Imm => f!(alu::<V, B, $o, $s, 4>),
            }
        };
    }
    macro_rules! by_s {
        ($o:expr) => {
            if s { by_sh!($o, true) } else { by_sh!($o, false) }
        };
    }
    match op {
        AluOp::And => by_s!(AND),
        AluOp::Eor => by_s!(EOR),
        AluOp::Sub => by_s!(SUB),
        AluOp::Rsb => by_s!(RSB),
        AluOp::Add => by_s!(ADD),
        AluOp::Adc => by_s!(ADC),
        AluOp::Sbc => by_s!(SBC),
        AluOp::Rsc => by_s!(RSC),
        AluOp::Tst => by_sh!(TST, true),
        AluOp::Teq => by_sh!(TEQ, true),
        AluOp::Cmp => by_sh!(CMP, true),
        AluOp::Cmn => by_sh!(CMN, true),
        AluOp::Orr => by_s!(ORR),
        AluOp::Mov => by_s!(MOV),
        AluOp::Bic => by_s!(BIC),
        AluOp::Mvn => by_s!(MVN),
    }
}

fn mul_fn<V: CoreVariant, B: MgbaBus>(op: MulOp, s: bool) -> Handler<V, B> {
    macro_rules! s {
        ($e:ident, $($g:tt)*) => {
            if s { f!($e::<V, B, $($g)* true>) } else { f!($e::<V, B, $($g)* false>) }
        };
    }
    match op {
        MulOp::Mul => s!(mul, false,),
        MulOp::Mla => s!(mul, true,),
        MulOp::Umull => s!(mul_long, false, false,),
        MulOp::Umlal => s!(mul_long, false, true,),
        MulOp::Smull => s!(mul_long, true, false,),
        MulOp::Smlal => s!(mul_long, true, true,),
    }
}

fn word_fn<V: CoreVariant, B: MgbaBus>(op: WordOp, offset: WordOffset, p: bool, u: bool, w: bool) -> Handler<V, B> {
    macro_rules! puw {
        ($o:expr, $off:expr) => {
            match (p, u, w) {
                (false, false, _) => f!(word::<V, B, $o, $off, false, false, false>),
                (false, true, _) => f!(word::<V, B, $o, $off, false, true, false>),
                (true, false, false) => f!(word::<V, B, $o, $off, true, false, false>),
                (true, false, true) => f!(word::<V, B, $o, $off, true, false, true>),
                (true, true, false) => f!(word::<V, B, $o, $off, true, true, false>),
                (true, true, true) => f!(word::<V, B, $o, $off, true, true, true>),
            }
        };
    }
    macro_rules! off {
        ($o:expr) => {
            match offset {
                WordOffset::Imm => puw!($o, 0),
                WordOffset::Reg(Shift::Lsl) => puw!($o, 1),
                WordOffset::Reg(Shift::Lsr) => puw!($o, 2),
                WordOffset::Reg(Shift::Asr) => puw!($o, 3),
                WordOffset::Reg(Shift::Ror) => puw!($o, 4),
            }
        };
    }
    match op {
        WordOp::Str => off!(W_STR),
        WordOp::Ldr => off!(W_LDR),
        WordOp::Strb => off!(W_STRB),
        WordOp::Ldrb => off!(W_LDRB),
        WordOp::Strt => off!(W_STRT),
        WordOp::Ldrt => off!(W_LDRT),
        WordOp::Strbt => off!(W_STRBT),
        WordOp::Ldrbt => off!(W_LDRBT),
    }
}

fn half_fn<V: CoreVariant, B: MgbaBus>(op: HalfOp, imm: bool, p: bool, u: bool, w: bool) -> Handler<V, B> {
    macro_rules! puw {
        ($o:expr, $i:expr) => {
            match (p, u, w) {
                (false, false, _) => f!(half::<V, B, $o, $i, false, false, false>),
                (false, true, _) => f!(half::<V, B, $o, $i, false, true, false>),
                (true, false, false) => f!(half::<V, B, $o, $i, true, false, false>),
                (true, false, true) => f!(half::<V, B, $o, $i, true, false, true>),
                (true, true, false) => f!(half::<V, B, $o, $i, true, true, false>),
                (true, true, true) => f!(half::<V, B, $o, $i, true, true, true>),
            }
        };
    }
    macro_rules! i {
        ($o:expr) => {
            if imm { puw!($o, true) } else { puw!($o, false) }
        };
    }
    match op {
        HalfOp::Strh => i!(0),
        HalfOp::Ldrh => i!(1),
        HalfOp::Ldrsb => i!(2),
        HalfOp::Ldrsh => i!(3),
    }
}

fn block_fn<V: CoreVariant, B: MgbaBus>(load: bool, s: bool, dir: BlockDir, w: bool) -> Handler<V, B> {
    macro_rules! dw {
        ($l:expr, $s:expr) => {
            match (dir, w) {
                (BlockDir::Da, false) => f!(block::<V, B, $l, $s, { BlockDir::Da as u8 }, false>),
                (BlockDir::Da, true) => f!(block::<V, B, $l, $s, { BlockDir::Da as u8 }, true>),
                (BlockDir::Ia, false) => f!(block::<V, B, $l, $s, { BlockDir::Ia as u8 }, false>),
                (BlockDir::Ia, true) => f!(block::<V, B, $l, $s, { BlockDir::Ia as u8 }, true>),
                (BlockDir::Db, false) => f!(block::<V, B, $l, $s, { BlockDir::Db as u8 }, false>),
                (BlockDir::Db, true) => f!(block::<V, B, $l, $s, { BlockDir::Db as u8 }, true>),
                (BlockDir::Ib, false) => f!(block::<V, B, $l, $s, { BlockDir::Ib as u8 }, false>),
                (BlockDir::Ib, true) => f!(block::<V, B, $l, $s, { BlockDir::Ib as u8 }, true>),
            }
        };
    }
    match (load, s) {
        (false, false) => dw!(false, false),
        (false, true) => dw!(false, true),
        (true, false) => dw!(true, false),
        (true, true) => dw!(true, true),
    }
}

/// The handler of a class.
pub(crate) fn handler<V: CoreVariant, B: MgbaBus>(class: ArmClass) -> Handler<V, B> {
    match class {
        ArmClass::Alu { op, s, operand } => alu_fn(op, s, operand),
        ArmClass::Mul { op, s } => mul_fn(op, s),
        ArmClass::Half { op, imm, p, u, w } => half_fn(op, imm, p, u, w),
        ArmClass::Word { op, offset, p, u, w } => word_fn(op, offset, p, u, w),
        ArmClass::Block { load, s, dir, w } => block_fn(load, s, dir, w),
        ArmClass::Swp { byte } => {
            if byte {
                f!(swp::<V, B, true>)
            } else {
                f!(swp::<V, B, false>)
            }
        }
        ArmClass::Mrs { spsr } => {
            if spsr {
                f!(mrs::<V, B, true>)
            } else {
                f!(mrs::<V, B, false>)
            }
        }
        ArmClass::Msr { spsr, imm } => match (spsr, imm) {
            (false, false) => f!(msr::<V, B, false>),
            (false, true) => f!(msr::<V, B, true>),
            (true, false) => f!(msr_spsr::<V, B, false>),
            (true, true) => f!(msr_spsr::<V, B, true>),
        },
        ArmClass::Bx => f!(bx::<V, B>),
        ArmClass::Bkpt => f!(bkpt::<V, B>),
        ArmClass::B => f!(b::<V, B>),
        ArmClass::Bl => f!(bl::<V, B>),
        ArmClass::Swi => f!(swi::<V, B>),
        ArmClass::Stc | ArmClass::Ldc | ArmClass::Cdp | ArmClass::Mcr | ArmClass::Mrc | ArmClass::Ill => {
            f!(ill::<V, B>)
        }
    }
}

/// Fills the 4,096-entry table from mGBA's classes (`ngfxe_isa_arm::ArmClass::of_index`).
pub(crate) fn build_table<V: CoreVariant, B: MgbaBus>(t: &mut [Handler<V, B>; 0x1000]) {
    for (i, slot) in t.iter_mut().enumerate() {
        *slot = handler::<V, B>(ArmClass::of_index(i as u16));
    }
}
