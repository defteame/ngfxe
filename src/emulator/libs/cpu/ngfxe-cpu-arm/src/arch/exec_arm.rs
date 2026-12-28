// SPDX-License-Identifier: MPL-2.0

//! The ARM instructions by the architecture manual (ARMv4T), dispatched on `ngfxe-isa-arm`'s decode classes. Every
//! handler reads `r15` as the instruction's address + 8 (+ 12 where the part reads it a cycle later: an operand of a
//! register-specified shift, a stored `r15`), writes nothing when one of its accesses aborts, and sets `branched` when
//! it writes `r15`.

use ngfxe_isa_arm::arm::{AluOp, BlockDir, HalfOp, MulOp, Operand2, Shift, WordOffset, WordOp};
use ngfxe_isa_arm::{ArmClass, b_offset};

use crate::arch::{Arm, Prefetched};
use crate::bus::ArmBus;
use crate::cache::Caches;
use crate::cp::{Coprocessor, CpReg, CpWrite};
use crate::mmu::Mmu;
use crate::regs::{PC, mode, mode_has_spsr, psr};
use crate::variant::CoreVariant;

/// N, Z, C and V.
const FLAGS: u32 = psr::N | psr::Z | psr::C | psr::V;

/// An immediate shift's result and carry-out (ARM's shifter operand, Thumb's format 1).
#[inline(always)]
pub(super) fn shift_imm(sh: Shift, v: u32, amount: u32, c: u32) -> (u32, u32) {
    match sh {
        Shift::Lsl => {
            if amount == 0 {
                (v, c)
            } else {
                (v << amount, (v >> (32 - amount)) & 1)
            }
        }
        // LSR #0 and ASR #0 encode #32
        Shift::Lsr => {
            if amount == 0 {
                (0, v >> 31)
            } else {
                (v >> amount, (v >> (amount - 1)) & 1)
            }
        }
        Shift::Asr => {
            if amount == 0 {
                (((v as i32) >> 31) as u32, v >> 31)
            } else {
                (((v as i32) >> amount) as u32, (v >> (amount - 1)) & 1)
            }
        }
        // ROR #0 encodes RRX
        Shift::Ror => {
            if amount == 0 {
                ((c << 31) | (v >> 1), v & 1)
            } else {
                (v.rotate_right(amount), (v >> (amount - 1)) & 1)
            }
        }
    }
}

/// A register-specified shift's result and carry-out (`amount` the bottom byte of Rs; Thumb's shifts by a register
/// too).
#[inline(always)]
pub(super) fn shift_reg(sh: Shift, v: u32, amount: u32, c: u32) -> (u32, u32) {
    if amount == 0 {
        return (v, c);
    }
    match sh {
        Shift::Lsl => match amount {
            1..=31 => (v << amount, (v >> (32 - amount)) & 1),
            32 => (0, v & 1),
            _ => (0, 0),
        },
        Shift::Lsr => match amount {
            1..=31 => (v >> amount, (v >> (amount - 1)) & 1),
            32 => (0, v >> 31),
            _ => (0, 0),
        },
        Shift::Asr => {
            if amount < 32 {
                (((v as i32) >> amount) as u32, (v >> (amount - 1)) & 1)
            } else {
                (((v as i32) >> 31) as u32, v >> 31)
            }
        }
        Shift::Ror => {
            let r = amount & 31;
            if r == 0 {
                (v, v >> 31)
            } else {
                (v.rotate_right(r), (v >> (r - 1)) & 1)
            }
        }
    }
}

/// `a + b + carry` with its carry-out and overflow (both instruction sets' additions and subtractions).
#[inline(always)]
pub(super) fn add_with_carry(a: u32, b: u32, carry: u32) -> (u32, u32, u32) {
    let wide = u64::from(a) + u64::from(b) + u64::from(carry);
    let r = wide as u32;
    let v = (!(a ^ b) & (a ^ r)) >> 31;
    (r, (wide >> 32) as u32, v)
}

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// CPSR.C as 0 or 1.
    #[inline(always)]
    pub(crate) fn carry(&self) -> u32 {
        (self.regs.cpsr >> 29) & 1
    }

    /// N and Z from `r`; C from `c`; V from `v` (bit 0 each), the rest of the CPSR kept.
    #[inline(always)]
    pub(crate) fn set_nzcv(&mut self, r: u32, c: u32, v: u32) {
        self.regs.cpsr =
            (self.regs.cpsr & !FLAGS) | (r & psr::N) | (u32::from(r == 0) << 30) | ((c & 1) << 29) | ((v & 1) << 28);
    }

    /// N and Z from `r`, C from `c`, V kept.
    #[inline(always)]
    pub(crate) fn set_nzc(&mut self, r: u32, c: u32) {
        self.regs.cpsr =
            (self.regs.cpsr & !(psr::N | psr::Z | psr::C)) | (r & psr::N) | (u32::from(r == 0) << 30) | ((c & 1) << 29);
    }

    /// N and Z from `r`, C and V kept.
    #[inline(always)]
    pub(crate) fn set_nz(&mut self, r: u32) {
        self.regs.cpsr = (self.regs.cpsr & !(psr::N | psr::Z)) | (r & psr::N) | (u32::from(r == 0) << 30);
    }

    /// Writes r15 from an ARM-state instruction (a data-processing result, a load): bits 1:0 ignored, or bit 0 if a
    /// CPSR restored with the write left the core in Thumb state.
    #[inline(always)]
    pub(crate) fn write_pc(&mut self, v: u32) {
        let mask = if self.regs.cpsr & psr::T != 0 { !1 } else { !3 };
        self.regs.r[PC] = v & mask;
        self.branched = true;
    }

    /// Writes register `rd`: r15 is a branch.
    #[inline(always)]
    pub(crate) fn write_reg(&mut self, rd: usize, v: u32) {
        if rd == PC {
            self.write_pc(v);
        } else {
            self.regs.r[rd] = v;
        }
    }

    /// The register a store writes from: r15 reads + 12.
    #[inline(always)]
    fn store_value(&self, rd: usize) -> u32 {
        if rd == PC {
            self.regs.r[PC].wrapping_add(4)
        } else {
            self.regs.r[rd]
        }
    }

    pub(crate) fn exec_arm(&mut self, bus: &mut B, op: u32, class: ArmClass) {
        match class {
            ArmClass::Alu { op: aop, s, operand } => self.alu(op, aop, s, operand),
            ArmClass::Mul { op: mop, s } => self.mul(op, mop, s),
            ArmClass::Half { op: hop, imm, p, u, w } => self.half(bus, op, hop, imm, p, u, w),
            ArmClass::Word {
                op: wop,
                offset,
                p,
                u,
                w,
            } => self.word(bus, op, wop, offset, p, u, w),
            ArmClass::Block { load, s, dir, w } => self.block(bus, op, load, s, dir, w),
            ArmClass::Swp { byte } => self.swp(bus, op, byte),
            ArmClass::Mrs { spsr } => self.mrs(op, spsr),
            ArmClass::Msr { spsr, imm } => self.msr(op, spsr, imm),
            ArmClass::Bx => {
                let t = self.regs.r[(op & 0xF) as usize];
                self.bx(t);
            }
            ArmClass::B => {
                let t = self.regs.r[PC].wrapping_add(b_offset(op));
                self.regs.r[PC] = t;
                self.branched = true;
            }
            ArmClass::Bl => {
                let t = self.regs.r[PC].wrapping_add(b_offset(op));
                self.regs.r[14] = self.exec_pc.wrapping_add(4);
                self.regs.r[PC] = t;
                self.branched = true;
            }
            ArmClass::Swi => self.swi(),
            ArmClass::Mcr => self.mcr(bus, op),
            ArmClass::Mrc => self.mrc(op),
            ArmClass::Cdp | ArmClass::Ldc | ArmClass::Stc => {
                if !self.cp15.other(op) {
                    self.undefined();
                }
            }
            // BKPT is ARMv5's
            ArmClass::Bkpt | ArmClass::Ill => self.undefined(),
        }
    }

    /// `BX`: bit 0 chooses Thumb. An ARM-state target's bit 1 is ignored: ARMv4T leaves it UNPREDICTABLE, a pre-v6
    /// core fetches the word below, and software relies on it (a Thumb `bx pc` at a halfword address; qembian, a QEMU
    /// board for the WD2 phones, found the 6600's NOS doing so \[R\]).
    #[inline(always)]
    pub(crate) fn bx(&mut self, t: u32) {
        if t & 1 != 0 {
            self.regs.cpsr |= psr::T;
            self.regs.r[PC] = t & !1;
        } else {
            self.regs.cpsr &= !psr::T;
            self.regs.r[PC] = t & !3;
        }
        self.branched = true;
    }

    // --- data processing ----------------------------------------------------------------------------------------

    fn alu(&mut self, op: u32, aop: AluOp, s: bool, operand: Operand2) {
        let c = self.carry();
        let rn_i = ((op >> 16) & 0xF) as usize;
        let rd = ((op >> 12) & 0xF) as usize;
        let (op2, sc, reg_shift) = match operand {
            Operand2::Imm => {
                let rot = (op >> 7) & 0x1E;
                let v = (op & 0xFF).rotate_right(rot);
                (v, if rot == 0 { c } else { v >> 31 }, false)
            }
            Operand2::Reg(sh) => {
                let rm_i = (op & 0xF) as usize;
                if op & 0x10 != 0 {
                    // a register-specified shift: r15 as Rm reads + 12
                    let mut rm = self.regs.r[rm_i];
                    if rm_i == PC {
                        rm = rm.wrapping_add(4);
                    }
                    let amount = self.regs.r[((op >> 8) & 0xF) as usize] & 0xFF;
                    let (v, carry) = shift_reg(sh, rm, amount, c);
                    (v, carry, true)
                } else {
                    let (v, carry) = shift_imm(sh, self.regs.r[rm_i], (op >> 7) & 0x1F, c);
                    (v, carry, false)
                }
            }
        };
        let mut rn = self.regs.r[rn_i];
        if reg_shift && rn_i == PC {
            rn = rn.wrapping_add(4);
        }
        let (r, cf, vf, arith) = match aop {
            AluOp::And | AluOp::Tst => (rn & op2, sc, 0, false),
            AluOp::Eor | AluOp::Teq => (rn ^ op2, sc, 0, false),
            AluOp::Orr => (rn | op2, sc, 0, false),
            AluOp::Bic => (rn & !op2, sc, 0, false),
            AluOp::Mov => (op2, sc, 0, false),
            AluOp::Mvn => (!op2, sc, 0, false),
            AluOp::Add | AluOp::Cmn => {
                let (r, c, v) = add_with_carry(rn, op2, 0);
                (r, c, v, true)
            }
            AluOp::Adc => {
                let (r, c, v) = add_with_carry(rn, op2, c);
                (r, c, v, true)
            }
            AluOp::Sub | AluOp::Cmp => {
                let (r, c, v) = add_with_carry(rn, !op2, 1);
                (r, c, v, true)
            }
            AluOp::Sbc => {
                let (r, c, v) = add_with_carry(rn, !op2, c);
                (r, c, v, true)
            }
            AluOp::Rsb => {
                let (r, c, v) = add_with_carry(op2, !rn, 1);
                (r, c, v, true)
            }
            AluOp::Rsc => {
                let (r, c, v) = add_with_carry(op2, !rn, c);
                (r, c, v, true)
            }
        };
        // With S and Rd = r15 in a mode with an SPSR, the CPSR is restored from it instead of taking the flags (the
        // exception return; for a test operation, the ARMv3 `P` form the ARM7TDMI still runs so); in a mode without
        // one the flags are set as usual. The CPSR is restored before r15 is written, so the result's alignment
        // follows the state it restores.
        let restores = s && rd == PC && mode_has_spsr(self.regs.cpsr & psr::MODE);
        if restores {
            self.restore_cpsr();
        } else if s {
            if arith {
                self.set_nzcv(r, cf, vf);
            } else {
                self.set_nzc(r, cf);
            }
        }
        if !aop.is_test() {
            self.write_reg(rd, r);
        }
    }

    // --- multiplies ---------------------------------------------------------------------------------------------

    fn mul(&mut self, op: u32, mop: MulOp, s: bool) {
        let rm = self.regs.r[(op & 0xF) as usize];
        let rs = self.regs.r[((op >> 8) & 0xF) as usize];
        // the multiplier's early termination, by its operand as it was
        self.extra = ngfxe_isa_arm::arm9::multiplier(rs, ngfxe_isa_arm::arm9::signed(mop));
        let hi_i = ((op >> 16) & 0xF) as usize;
        let lo_i = ((op >> 12) & 0xF) as usize;
        match mop {
            MulOp::Mul | MulOp::Mla => {
                let mut r = rm.wrapping_mul(rs);
                if mop == MulOp::Mla {
                    r = r.wrapping_add(self.regs.r[lo_i]);
                }
                self.write_reg(hi_i, r);
                if s {
                    // C is left as it was (the manual leaves it UNPREDICTABLE on ARMv4; ARMv5 keeps it)
                    self.set_nz(r);
                }
            }
            _ => {
                let wide = match mop {
                    MulOp::Umull | MulOp::Umlal => u64::from(rm) * u64::from(rs),
                    _ => (i64::from(rm as i32) * i64::from(rs as i32)) as u64,
                };
                let r = if matches!(mop, MulOp::Umlal | MulOp::Smlal) {
                    let acc = (u64::from(self.regs.r[hi_i]) << 32) | u64::from(self.regs.r[lo_i]);
                    wide.wrapping_add(acc)
                } else {
                    wide
                };
                self.write_reg(lo_i, r as u32);
                self.write_reg(hi_i, (r >> 32) as u32);
                if s {
                    // N and Z of the 64-bit result; C and V as they were
                    self.regs.cpsr =
                        (self.regs.cpsr & !(psr::N | psr::Z)) | ((r >> 32) as u32 & psr::N) | (u32::from(r == 0) << 30);
                }
            }
        }
    }

    // --- transfers ----------------------------------------------------------------------------------------------

    /// Addressing mode 2's offset.
    #[inline(always)]
    fn mode2_offset(&self, op: u32, offset: WordOffset) -> u32 {
        match offset {
            WordOffset::Imm => op & 0xFFF,
            WordOffset::Reg(sh) => shift_imm(sh, self.regs.r[(op & 0xF) as usize], (op >> 7) & 0x1F, self.carry()).0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn word(&mut self, bus: &mut B, op: u32, wop: WordOp, offset: WordOffset, p: bool, u: bool, w: bool) {
        let rn = ((op >> 16) & 0xF) as usize;
        let rd = ((op >> 12) & 0xF) as usize;
        let off = self.mode2_offset(op, offset);
        let base = self.regs.r[rn];
        let moved = if u {
            base.wrapping_add(off)
        } else {
            base.wrapping_sub(off)
        };
        let addr = if p { moved } else { base };
        let wb = !p || w;
        let user = matches!(wop, WordOp::Strt | WordOp::Ldrt | WordOp::Strbt | WordOp::Ldrbt);
        match wop {
            WordOp::Ldr | WordOp::Ldrt | WordOp::Ldrb | WordOp::Ldrbt => {
                let byte = matches!(wop, WordOp::Ldrb | WordOp::Ldrbt);
                let v = if byte {
                    self.read(bus, addr, 1, user)
                } else {
                    self.read_word_rotated(bus, addr, user)
                };
                let Some(v) = v else { return };
                if wb {
                    self.write_reg(rn, moved);
                }
                // the load wins over a writeback to the same register
                self.write_reg(rd, v);
            }
            _ => {
                let v = self.store_value(rd);
                let ok = if matches!(wop, WordOp::Strb | WordOp::Strbt) {
                    self.write(bus, addr, 1, v & 0xFF, user)
                } else {
                    self.write(bus, addr, 4, v, user)
                };
                if ok && wb {
                    self.write_reg(rn, moved);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn half(&mut self, bus: &mut B, op: u32, hop: HalfOp, imm: bool, p: bool, u: bool, w: bool) {
        let rn = ((op >> 16) & 0xF) as usize;
        let rd = ((op >> 12) & 0xF) as usize;
        let off = if imm {
            ((op >> 4) & 0xF0) | (op & 0xF)
        } else {
            self.regs.r[(op & 0xF) as usize]
        };
        let base = self.regs.r[rn];
        let moved = if u {
            base.wrapping_add(off)
        } else {
            base.wrapping_sub(off)
        };
        let addr = if p { moved } else { base };
        let wb = !p || w;
        match hop {
            HalfOp::Strh => {
                let v = self.store_value(rd) & 0xFFFF;
                if self.write(bus, addr, 2, v, false) && wb {
                    self.write_reg(rn, moved);
                }
            }
            _ => {
                let v = match hop {
                    HalfOp::Ldrh => self.read(bus, addr, 2, false),
                    HalfOp::Ldrsb => self.read(bus, addr, 1, false).map(|b| b as u8 as i8 as i32 as u32),
                    // an odd address sign-extends the low byte of what the bus returns (the ARM7TDMI's; UNPREDICTABLE)
                    _ => self.read(bus, addr, 2, false).map(|h| {
                        if addr & 1 != 0 {
                            h as u8 as i8 as i32 as u32
                        } else {
                            h as u16 as i16 as i32 as u32
                        }
                    }),
                };
                let Some(v) = v else { return };
                if wb {
                    self.write_reg(rn, moved);
                }
                self.write_reg(rd, v);
            }
        }
    }

    /// A user-bank register (`LDM^`/`STM^` without r15) as the User mode sees it.
    #[inline]
    fn user_reg(&self, i: usize) -> u32 {
        let m = self.regs.bank_mode;
        if (8..=12).contains(&i) && m == mode::FIQ {
            self.regs.banked[0][2 + i - 8]
        } else if (13..=14).contains(&i) && crate::regs::select_bank(m) != 0 {
            self.regs.banked[0][i - 13]
        } else {
            self.regs.r[i]
        }
    }

    /// Sets a user-bank register; one another mode's bank holds is counted ([`ArchEvents::bank_writes`]).
    ///
    /// [`ArchEvents::bank_writes`]: crate::arch::ArchEvents::bank_writes
    #[inline]
    fn set_user_reg(&mut self, i: usize, v: u32) {
        let m = self.regs.bank_mode;
        if (8..=12).contains(&i) && m == mode::FIQ {
            self.regs.banked[0][2 + i - 8] = v;
            self.bank_writes = self.bank_writes.wrapping_add(1);
        } else if (13..=14).contains(&i) && crate::regs::select_bank(m) != 0 {
            self.regs.banked[0][i - 13] = v;
            self.bank_writes = self.bank_writes.wrapping_add(1);
        } else {
            self.regs.r[i] = v;
        }
    }

    fn block(&mut self, bus: &mut B, op: u32, load: bool, s: bool, dir: BlockDir, w: bool) {
        let rn = ((op >> 16) & 0xF) as usize;
        let list = op & 0xFFFF;
        let base = self.regs.r[rn];
        // an empty list moves the base by 0x40 and transfers r15 alone (the ARM7TDMI's; UNPREDICTABLE)
        let (mask, n) = if list == 0 {
            (1 << PC, 16)
        } else {
            (list, list.count_ones())
        };
        let span = 4 * n;
        let start = match dir {
            BlockDir::Ia => base,
            BlockDir::Ib => base.wrapping_add(4),
            BlockDir::Da => base.wrapping_sub(span).wrapping_add(4),
            BlockDir::Db => base.wrapping_sub(span),
        };
        let moved = if dir.down() {
            base.wrapping_sub(span)
        } else {
            base.wrapping_add(span)
        };
        let regs: [usize; 16] = core::array::from_fn(|i| i);
        let in_list = |i: usize| mask & (1 << i) != 0;
        if load {
            let count = mask.count_ones() as usize;
            let mut vals = [0u32; 16];
            if self.read_block(bus, start, count, &mut vals).is_none() {
                return;
            }
            let user_bank = s && !in_list(PC);
            // the base is written back unless it is in the list (the load wins); a user-bank transfer writes back the
            // User mode's register (the ARM7TDMI's; UNPREDICTABLE)
            if w && !in_list(rn) {
                if user_bank {
                    self.set_user_reg(rn, moved);
                } else {
                    self.write_reg(rn, moved);
                }
            }
            for (k, &i) in regs.iter().filter(|&&i| in_list(i)).enumerate() {
                let v = vals[k];
                if i == PC {
                    if s {
                        self.restore_cpsr();
                    }
                    self.write_pc(v);
                } else if user_bank {
                    self.set_user_reg(i, v);
                } else {
                    self.regs.r[i] = v;
                }
            }
        } else {
            let user_bank = s;
            // with writeback, a base that is not the lowest register of the list is stored as written back, unless the
            // variant stores the old one
            let lowest = mask.trailing_zeros() as usize;
            let mut a = start;
            for &i in regs.iter().filter(|&&i| in_list(i)) {
                let v = if i == rn && w && i != lowest && !V::STORES_OLD_BASE {
                    moved
                } else if i == PC {
                    self.regs.r[PC].wrapping_add(4)
                } else if user_bank {
                    self.user_reg(i)
                } else {
                    self.regs.r[i]
                };
                if !self.write(bus, a, 4, v, false) {
                    return;
                }
                a = a.wrapping_add(4);
            }
            if w {
                if user_bank {
                    self.set_user_reg(rn, moved);
                } else {
                    self.write_reg(rn, moved);
                }
            }
        }
    }

    fn swp(&mut self, bus: &mut B, op: u32, byte: bool) {
        let rn = ((op >> 16) & 0xF) as usize;
        let rd = ((op >> 12) & 0xF) as usize;
        let rm = (op & 0xF) as usize;
        let addr = self.regs.r[rn];
        let src = self.regs.r[rm];
        let old = if byte {
            self.read(bus, addr, 1, false)
        } else {
            self.read_word_rotated(bus, addr, false)
        };
        let Some(old) = old else { return };
        let ok = if byte {
            self.write(bus, addr, 1, src & 0xFF, false)
        } else {
            self.write(bus, addr, 4, src, false)
        };
        if ok {
            self.write_reg(rd, old);
        }
    }

    // --- the status registers -----------------------------------------------------------------------------------

    /// `MRS`: the CPSR, or the SPSR (the CPSR in a mode without one).
    fn mrs(&mut self, op: u32, spsr: bool) {
        let rd = ((op >> 12) & 0xF) as usize;
        let v = if spsr && mode_has_spsr(self.regs.cpsr & psr::MODE) {
            self.regs.spsr
        } else {
            self.regs.cpsr
        };
        self.write_reg(rd, v);
    }

    /// `MSR`: every bit of the fields it names (`c` 7:0, `x` 15:8, `s` 23:16, `f` 31:24) that the variant's PSRs keep
    /// ([`CoreVariant::PSR_BITS`]), the CPSR's M\[4\] as one; User mode writes the flags only; the SPSR of a mode
    /// without one is not written.
    fn msr(&mut self, op: u32, spsr: bool, imm: bool) {
        let operand = if imm {
            (op & 0xFF).rotate_right((op >> 7) & 0x1E)
        } else {
            self.regs.r[(op & 0xF) as usize]
        };
        let mut mask = (if op & (1 << 16) != 0 { 0x0000_00FF } else { 0 })
            | (if op & (1 << 17) != 0 { 0x0000_FF00 } else { 0 })
            | (if op & (1 << 18) != 0 { 0x00FF_0000 } else { 0 })
            | (if op & (1 << 19) != 0 { 0xFF00_0000 } else { 0 });
        mask &= V::PSR_BITS;
        if spsr {
            if mode_has_spsr(self.regs.cpsr & psr::MODE) {
                self.regs.spsr = (self.regs.spsr & !mask) | (operand & mask);
            }
            return;
        }
        if !self.privileged() {
            mask &= 0xFF00_0000;
        }
        let mut v = (self.regs.cpsr & !mask) | (operand & mask);
        if mask & 0xFF != 0 {
            // M[4] reads as one: ARMv4T has no 26-bit modes
            v |= 0x10;
        }
        self.set_cpsr(v);
    }

    // --- the coprocessor ----------------------------------------------------------------------------------------

    fn mcr(&mut self, bus: &mut B, op: u32) {
        self.cp_writes = self.cp_writes.wrapping_add(1);
        let rd = ((op >> 12) & 0xF) as usize;
        let v = self.store_value(rd);
        let privileged = self.privileged();
        // with a regime lag: what the pipeline holds as the MCR executes, before its write reaches the translation
        let ahead = if V::REGIME_LAG > 0 {
            self.prefetch(bus)
        } else {
            Prefetched::NONE
        };
        let generation = self.mmu.generation();
        let reg = CpReg::of(op);
        let wrote = self.cp15.write(&mut self.mmu, reg, v, privileged);
        if V::Caches::PRESENT && wrote.is_some() {
            self.cache_order(bus, reg, v);
        }
        match wrote {
            None => self.undefined(),
            // the core keeps no code made from memory, so an instruction-cache invalidation drops nothing
            Some(CpWrite::Done | CpWrite::Code { .. }) => {}
            Some(CpWrite::Regime) => self.drop_window(),
            Some(CpWrite::Control) => {
                if V::REGIME_LAG > 0 && self.mmu.generation() != generation {
                    self.prefetched = ahead;
                }
                self.drop_window();
            }
            Some(CpWrite::Wait) => self.waiting = true,
        }
    }

    fn mrc(&mut self, op: u32) {
        let rd = ((op >> 12) & 0xF) as usize;
        let privileged = self.privileged();
        match self.cp15.read(&self.mmu, CpReg::of(op), privileged) {
            None => self.undefined(),
            // to r15: the flags take bits 31:28
            Some(v) if rd == PC => self.regs.cpsr = (self.regs.cpsr & !FLAGS) | (v & FLAGS),
            Some(v) => self.regs.r[rd] = v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_immediate_shifts_encode_32_and_rrx_at_zero() {
        assert_eq!(shift_imm(Shift::Lsl, 0x8000_0001, 0, 1), (0x8000_0001, 1));
        assert_eq!(shift_imm(Shift::Lsr, 0x8000_0001, 0, 0), (0, 1));
        assert_eq!(shift_imm(Shift::Asr, 0x8000_0000, 0, 0), (0xFFFF_FFFF, 1));
        assert_eq!(shift_imm(Shift::Ror, 0x0000_0003, 0, 1), (0x8000_0001, 1));
        assert_eq!(shift_imm(Shift::Ror, 0x0000_0003, 1, 0), (0x8000_0001, 1));
    }

    #[test]
    fn the_register_shifts_past_32() {
        assert_eq!(shift_reg(Shift::Lsl, 0x0000_0001, 32, 0), (0, 1));
        assert_eq!(shift_reg(Shift::Lsl, 0x0000_0001, 33, 1), (0, 0));
        assert_eq!(shift_reg(Shift::Lsr, 0x8000_0000, 32, 0), (0, 1));
        assert_eq!(shift_reg(Shift::Asr, 0x8000_0000, 200, 0), (0xFFFF_FFFF, 1));
        assert_eq!(shift_reg(Shift::Ror, 0x8000_0001, 32, 0), (0x8000_0001, 1));
        assert_eq!(
            shift_reg(Shift::Ror, 0x8000_0001, 0, 0),
            (0x8000_0001, 0),
            "0: the carry kept"
        );
    }

    #[test]
    fn add_with_carry_flags() {
        assert_eq!(add_with_carry(0xFFFF_FFFF, 1, 0), (0, 1, 0));
        assert_eq!(add_with_carry(0x7FFF_FFFF, 1, 0), (0x8000_0000, 0, 1));
        // 5 − 7 as 5 + !7 + 1: a borrow (C clear)
        assert_eq!(add_with_carry(5, !7, 1), (0xFFFF_FFFE, 0, 0));
    }
}
