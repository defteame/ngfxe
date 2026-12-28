// SPDX-License-Identifier: MPL-2.0

//! The Thumb instructions by the architecture manual (ARMv4T), dispatched on `ngfxe-isa-arm`'s decode classes. `r15`
//! reads as the instruction's address + 4; ARMv4T's loads into r15 do not interwork (bit 0 is dropped, the state
//! stays Thumb); `BX` does.

use ngfxe_isa_arm::ThumbClass;
use ngfxe_isa_arm::arm::Shift;
use ngfxe_isa_arm::thumb::ThumbAluOp;

use crate::arch::Arm;
use crate::arch::exec_arm::{add_with_carry, shift_imm, shift_reg};
use crate::bus::ArmBus;
use crate::regs::{LR, PC, SP};
use crate::variant::CoreVariant;

impl<V: CoreVariant, B: ArmBus> Arm<V, B> {
    /// r15 written from Thumb: bit 0 dropped, Thumb kept.
    #[inline(always)]
    fn thumb_branch(&mut self, t: u32) {
        self.regs.r[PC] = t & !1;
        self.branched = true;
    }

    /// `a + b + c` into `rd` with the flags.
    #[inline(always)]
    fn t_add(&mut self, rd: usize, a: u32, b: u32, c: u32) {
        let (r, co, v) = add_with_carry(a, b, c);
        self.regs.r[rd] = r;
        self.set_nzcv(r, co, v);
    }

    /// The flags of `a + b + c`, nothing written.
    #[inline(always)]
    fn t_cmp(&mut self, a: u32, b: u32, c: u32) {
        let (r, co, v) = add_with_carry(a, b, c);
        self.set_nzcv(r, co, v);
    }

    pub(crate) fn exec_thumb(&mut self, bus: &mut B, op: u32, class: ThumbClass) {
        let r = |i: u32| (i & 7) as usize;
        let rd = r(op);
        let rs = r(op >> 3);
        let rn = r(op >> 6);
        let imm5 = (op >> 6) & 0x1F;
        let imm8 = op & 0xFF;
        let c = self.carry();
        match class {
            ThumbClass::Lsl1 | ThumbClass::Lsr1 | ThumbClass::Asr1 => {
                let sh = match class {
                    ThumbClass::Lsl1 => Shift::Lsl,
                    ThumbClass::Lsr1 => Shift::Lsr,
                    _ => Shift::Asr,
                };
                let (res, co) = shift_imm(sh, self.regs.r[rs], imm5, c);
                self.regs.r[rd] = res;
                self.set_nzc(res, co);
            }
            ThumbClass::Add3 => {
                let (a, b) = (self.regs.r[rs], self.regs.r[rn]);
                self.t_add(rd, a, b, 0);
            }
            ThumbClass::Sub3 => {
                let (a, b) = (self.regs.r[rs], self.regs.r[rn]);
                self.t_add(rd, a, !b, 1);
            }
            ThumbClass::Add1 => {
                let a = self.regs.r[rs];
                self.t_add(rd, a, (op >> 6) & 7, 0);
            }
            ThumbClass::Sub1 => {
                let a = self.regs.r[rs];
                self.t_add(rd, a, !((op >> 6) & 7), 1);
            }
            ThumbClass::Mov1 => {
                let d = r(op >> 8);
                self.regs.r[d] = imm8;
                self.set_nz(imm8);
            }
            ThumbClass::Cmp1 => {
                let a = self.regs.r[r(op >> 8)];
                self.t_cmp(a, !imm8, 1);
            }
            ThumbClass::Add2 => {
                let d = r(op >> 8);
                let a = self.regs.r[d];
                self.t_add(d, a, imm8, 0);
            }
            ThumbClass::Sub2 => {
                let d = r(op >> 8);
                let a = self.regs.r[d];
                self.t_add(d, a, !imm8, 1);
            }
            ThumbClass::Alu(aop) => self.thumb_alu(rd, rs, aop),
            ThumbClass::Add4 { h1, h2 } => {
                let d = rd + if h1 { 8 } else { 0 };
                let m = rs + if h2 { 8 } else { 0 };
                let v = self.regs.r[d].wrapping_add(self.regs.r[m]);
                if d == PC {
                    self.thumb_branch(v);
                } else {
                    self.regs.r[d] = v;
                }
            }
            ThumbClass::Cmp3 { h1, h2 } => {
                let n = rd + if h1 { 8 } else { 0 };
                let m = rs + if h2 { 8 } else { 0 };
                let (a, b) = (self.regs.r[n], self.regs.r[m]);
                self.t_cmp(a, !b, 1);
            }
            ThumbClass::Mov3 { h1, h2 } => {
                let d = rd + if h1 { 8 } else { 0 };
                let m = rs + if h2 { 8 } else { 0 };
                let v = self.regs.r[m];
                if d == PC {
                    self.thumb_branch(v);
                } else {
                    self.regs.r[d] = v;
                }
            }
            ThumbClass::Bx => {
                let m = ((op >> 3) & 0xF) as usize;
                let t = self.regs.r[m];
                self.bx(t);
            }
            ThumbClass::Ldr3 => {
                let a = (self.regs.r[PC] & !2).wrapping_add(imm8 << 2);
                if let Some(v) = self.read_word_rotated(bus, a, false) {
                    self.regs.r[r(op >> 8)] = v;
                }
            }
            ThumbClass::Str2 | ThumbClass::Strh2 | ThumbClass::Strb2 => {
                let a = self.regs.r[rs].wrapping_add(self.regs.r[rn]);
                let v = self.regs.r[rd];
                let _ = match class {
                    ThumbClass::Str2 => self.write(bus, a, 4, v, false),
                    ThumbClass::Strh2 => self.write(bus, a, 2, v & 0xFFFF, false),
                    _ => self.write(bus, a, 1, v & 0xFF, false),
                };
            }
            ThumbClass::Ldrsb | ThumbClass::Ldr2 | ThumbClass::Ldrh2 | ThumbClass::Ldrb2 | ThumbClass::Ldrsh => {
                let a = self.regs.r[rs].wrapping_add(self.regs.r[rn]);
                let v = match class {
                    ThumbClass::Ldr2 => self.read_word_rotated(bus, a, false),
                    ThumbClass::Ldrh2 => self.read(bus, a, 2, false),
                    ThumbClass::Ldrb2 => self.read(bus, a, 1, false),
                    ThumbClass::Ldrsb => self.read(bus, a, 1, false).map(|b| b as u8 as i8 as i32 as u32),
                    // an odd address sign-extends the low byte (the ARM7TDMI's; UNPREDICTABLE)
                    _ => self.read(bus, a, 2, false).map(|h| {
                        if a & 1 != 0 {
                            h as u8 as i8 as i32 as u32
                        } else {
                            h as u16 as i16 as i32 as u32
                        }
                    }),
                };
                if let Some(v) = v {
                    self.regs.r[rd] = v;
                }
            }
            ThumbClass::Str1 | ThumbClass::Strb1 | ThumbClass::Strh1 => {
                let base = self.regs.r[rs];
                let v = self.regs.r[rd];
                let _ = match class {
                    ThumbClass::Str1 => self.write(bus, base.wrapping_add(imm5 << 2), 4, v, false),
                    ThumbClass::Strb1 => self.write(bus, base.wrapping_add(imm5), 1, v & 0xFF, false),
                    _ => self.write(bus, base.wrapping_add(imm5 << 1), 2, v & 0xFFFF, false),
                };
            }
            ThumbClass::Ldr1 | ThumbClass::Ldrb1 | ThumbClass::Ldrh1 => {
                let base = self.regs.r[rs];
                let v = match class {
                    ThumbClass::Ldr1 => self.read_word_rotated(bus, base.wrapping_add(imm5 << 2), false),
                    ThumbClass::Ldrb1 => self.read(bus, base.wrapping_add(imm5), 1, false),
                    _ => self.read(bus, base.wrapping_add(imm5 << 1), 2, false),
                };
                if let Some(v) = v {
                    self.regs.r[rd] = v;
                }
            }
            ThumbClass::Str3 => {
                let a = self.regs.r[SP].wrapping_add(imm8 << 2);
                let v = self.regs.r[r(op >> 8)];
                let _ = self.write(bus, a, 4, v, false);
            }
            ThumbClass::Ldr4 => {
                let a = self.regs.r[SP].wrapping_add(imm8 << 2);
                if let Some(v) = self.read_word_rotated(bus, a, false) {
                    self.regs.r[r(op >> 8)] = v;
                }
            }
            ThumbClass::Add5 => self.regs.r[r(op >> 8)] = (self.regs.r[PC] & !2).wrapping_add(imm8 << 2),
            ThumbClass::Add6 => self.regs.r[r(op >> 8)] = self.regs.r[SP].wrapping_add(imm8 << 2),
            ThumbClass::Add7 => self.regs.r[SP] = self.regs.r[SP].wrapping_add((op & 0x7F) << 2),
            ThumbClass::Sub4 => self.regs.r[SP] = self.regs.r[SP].wrapping_sub((op & 0x7F) << 2),
            ThumbClass::Push | ThumbClass::PushR => {
                let lr = matches!(class, ThumbClass::PushR);
                let list = (op & 0xFF) | if lr { 1 << LR } else { 0 };
                self.thumb_stm(bus, SP, list, true);
            }
            ThumbClass::Pop | ThumbClass::PopR => {
                let pc = matches!(class, ThumbClass::PopR);
                let list = (op & 0xFF) | if pc { 1 << PC } else { 0 };
                self.thumb_ldm(bus, SP, list);
            }
            ThumbClass::Stmia => {
                let n = r(op >> 8);
                self.thumb_stm(bus, n, op & 0xFF, false);
            }
            ThumbClass::Ldmia => {
                let n = r(op >> 8);
                self.thumb_ldm(bus, n, op & 0xFF);
            }
            ThumbClass::Bcond(cond) => {
                if ngfxe_isa_arm::cond::passes(u32::from(cond), self.regs.cpsr) {
                    let off = ((imm8 << 24) as i32 >> 23) as u32;
                    let t = self.regs.r[PC].wrapping_add(off);
                    self.thumb_branch(t);
                }
            }
            ThumbClass::Swi => self.swi(),
            ThumbClass::B => {
                let off = (((op & 0x7FF) << 21) as i32 >> 20) as u32;
                let t = self.regs.r[PC].wrapping_add(off);
                self.thumb_branch(t);
            }
            ThumbClass::Bl1 => {
                let off = (((op & 0x7FF) << 21) as i32 >> 9) as u32;
                self.regs.r[LR] = self.regs.r[PC].wrapping_add(off);
            }
            ThumbClass::Bl2 => {
                let t = self.regs.r[LR].wrapping_add((op & 0x7FF) << 1);
                self.regs.r[LR] = self.exec_pc.wrapping_add(2) | 1;
                self.thumb_branch(t);
            }
            // BKPT is ARMv5's; the BLX forms and the 1101 1110 slot are undefined on ARMv4T
            ThumbClass::Bkpt | ThumbClass::Ill => self.undefined(),
        }
    }

    /// Format 4: the register ALU operations.
    fn thumb_alu(&mut self, rd: usize, rs: usize, aop: ThumbAluOp) {
        let a = self.regs.r[rd];
        let b = self.regs.r[rs];
        let c = self.carry();
        match aop {
            ThumbAluOp::And => {
                self.regs.r[rd] = a & b;
                self.set_nz(a & b);
            }
            ThumbAluOp::Eor => {
                self.regs.r[rd] = a ^ b;
                self.set_nz(a ^ b);
            }
            ThumbAluOp::Orr => {
                self.regs.r[rd] = a | b;
                self.set_nz(a | b);
            }
            ThumbAluOp::Bic => {
                self.regs.r[rd] = a & !b;
                self.set_nz(a & !b);
            }
            ThumbAluOp::Mvn => {
                self.regs.r[rd] = !b;
                self.set_nz(!b);
            }
            ThumbAluOp::Tst => self.set_nz(a & b),
            ThumbAluOp::Lsl | ThumbAluOp::Lsr | ThumbAluOp::Asr | ThumbAluOp::Ror => {
                let sh = match aop {
                    ThumbAluOp::Lsl => Shift::Lsl,
                    ThumbAluOp::Lsr => Shift::Lsr,
                    ThumbAluOp::Asr => Shift::Asr,
                    _ => Shift::Ror,
                };
                let (res, co) = shift_reg(sh, a, b & 0xFF, c);
                self.regs.r[rd] = res;
                self.set_nzc(res, co);
            }
            ThumbAluOp::Adc => self.t_add(rd, a, b, c),
            ThumbAluOp::Sbc => self.t_add(rd, a, !b, c),
            ThumbAluOp::Neg => self.t_add(rd, 0, !b, 1),
            ThumbAluOp::Cmp => self.t_cmp(a, !b, 1),
            ThumbAluOp::Cmn => self.t_cmp(a, b, 0),
            ThumbAluOp::Mul => {
                // ARM's `MULS Rd, Rs, Rd`: the multiplier operand is Rd as it was
                self.extra = ngfxe_isa_arm::arm9::multiplier(a, true);
                let r = a.wrapping_mul(b);
                self.regs.r[rd] = r;
                // C left as it was (UNPREDICTABLE on ARMv4; ARMv5 keeps it)
                self.set_nz(r);
            }
        }
    }

    /// `STMIA Rn!` (and `PUSH`, a decrement before from SP): every register stored, then the base written back; with
    /// the base in the list and not its lowest, the written-back base is stored, or the old one
    /// ([`CoreVariant::STORES_OLD_BASE`]). An empty list stores r15 and moves the base by 0x40 (the ARM7TDMI's;
    /// UNPREDICTABLE).
    fn thumb_stm(&mut self, bus: &mut B, rn: usize, list: u32, push: bool) {
        let base = self.regs.r[rn];
        let (mask, n) = if list == 0 {
            (1u32 << PC, 16)
        } else {
            (list, list.count_ones())
        };
        let moved = if push {
            base.wrapping_sub(4 * n)
        } else {
            base.wrapping_add(4 * n)
        };
        let start = if push { moved } else { base };
        let lowest = mask.trailing_zeros() as usize;
        let mut a = start;
        for i in 0..16 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let v = if i == rn && i != lowest && !V::STORES_OLD_BASE {
                moved
            } else if i == PC {
                // r15 + 2 (the ARM7TDMI's for the empty list)
                self.regs.r[PC].wrapping_add(2)
            } else {
                self.regs.r[i]
            };
            if !self.write(bus, a, 4, v, false) {
                return;
            }
            a = a.wrapping_add(4);
        }
        self.regs.r[rn] = moved;
    }

    /// `LDMIA Rn!` (and `POP`): every register loaded, the base written back unless it is in the list. An empty list
    /// loads r15 and moves the base by 0x40 (the ARM7TDMI's; UNPREDICTABLE).
    fn thumb_ldm(&mut self, bus: &mut B, rn: usize, list: u32) {
        let base = self.regs.r[rn];
        let (mask, n) = if list == 0 {
            (1u32 << PC, 16)
        } else {
            (list, list.count_ones())
        };
        let mut vals = [0u32; 16];
        if self
            .read_block(bus, base, mask.count_ones() as usize, &mut vals)
            .is_none()
        {
            return;
        }
        if mask & (1 << rn) == 0 {
            self.regs.r[rn] = base.wrapping_add(4 * n);
        }
        let mut k = 0;
        for i in 0..16 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let v = vals[k];
            k += 1;
            if i == PC {
                self.thumb_branch(v);
            } else {
                self.regs.r[i] = v;
            }
        }
    }
}
