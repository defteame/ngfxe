// SPDX-License-Identifier: MPL-2.0

//! **The shifter** (`arch/exec_arm.rs`'s `shift_imm` and `shift_reg`): a shift's result and its carry out (0 or 1), as
//! values of the IR. The IR's values are 64 bits wide, so one shift of the 32-bit operand gives the result and the bit
//! that left it.

use ngfxe_isa_arm::arm::Shift;
use ngfxe_xlat::ir::{Bin, Val};

use super::{Ix, c32};

impl Ix<'_, '_> {
    /// `v` shifted by the immediate `n` (0–31) and the carry out, `None` where C is kept: `LSL #0` is the value itself,
    /// `LSR #0` and `ASR #0` are by 32, `ROR #0` is `RRX`.
    pub(super) fn shift_imm(&mut self, sh: Shift, v: Val, n: u32) -> (Val, Option<Val>) {
        let by = i64::from(if n == 0 { 32 } else { n });
        match sh {
            Shift::Lsl if n == 0 => (v, None),
            Shift::Lsl => {
                let wide = self.b.shl(v, by);
                let c = self.b.shru(wide, 32);
                (self.m32(wide), Some(self.b.and(c, Val::C(1))))
            }
            Shift::Lsr => {
                let c = self.b.shru(v, by - 1);
                (self.b.shru(v, by), Some(self.b.and(c, Val::C(1))))
            }
            Shift::Asr => {
                let sv = self.b.sext(v, 32);
                let c = self.b.shru(v, by - 1);
                let r = self.b.shrs(sv, by);
                (self.m32(r), Some(self.b.and(c, Val::C(1))))
            }
            Shift::Ror if n == 0 => {
                let c0 = self.cflag();
                let hi = self.b.shl(c0, 31);
                let lo = self.b.shru(v, 1);
                (self.b.or(hi, lo), Some(self.b.and(v, Val::C(1))))
            }
            Shift::Ror => {
                let r = self.ror(v, c32(n));
                (r, Some(self.bit31(r)))
            }
        }
    }

    /// `v` shifted by a register's amount `s` (0–255) and the carry out, C as it was for an amount of 0.
    pub(super) fn shift_reg(&mut self, sh: Shift, v: Val, s: Val) -> (Val, Val) {
        let (r, c) = match sh {
            // by 33 or more neither the result nor the carry has a bit of the value
            Shift::Lsl => {
                let by = self.at_most(s, 33);
                let wide = self.b.bin(Bin::Shl, v, by);
                let c = self.b.shru(wide, 32);
                (self.m32(wide), self.b.and(c, Val::C(1)))
            }
            // the value one bit up, so that the last bit out stays, as bit 0
            Shift::Lsr => {
                let by = self.at_most(s, 33);
                let up = self.b.shl(v, 1);
                let t = self.b.bin(Bin::ShrU, up, by);
                (self.b.shru(t, 1), self.b.and(t, Val::C(1)))
            }
            // by 32 or more both are the sign
            Shift::Asr => {
                let by = self.at_most(s, 32);
                let sv = self.b.sext(v, 32);
                let up = self.b.shl(sv, 1);
                let t = self.b.bin(Bin::ShrS, up, by);
                let r = self.b.shrs(t, 1);
                (self.m32(r), self.b.and(t, Val::C(1)))
            }
            // by the amount's low five bits; the last bit out is the result's bit 31, for a multiple of 32 too
            Shift::Ror => {
                let by = self.b.and(s, Val::C(31));
                let r = self.ror(v, by);
                (r, self.bit31(r))
            }
        };
        let none = self.b.eqz(s);
        let c0 = self.cflag();
        (r, self.b.select(none, c0, c))
    }

    /// The smaller of `s` and `most`.
    fn at_most(&mut self, s: Val, most: i64) -> Val {
        let over = self.b.bin(Bin::GtU, s, Val::C(most));
        self.b.select(over, Val::C(most), s)
    }

    /// `v` rotated right by `n` (0–31).
    fn ror(&mut self, v: Val, n: Val) -> Val {
        let hi = self.b.shl(v, 32);
        let twice = self.b.or(hi, v);
        let r = self.b.bin(Bin::ShrU, twice, n);
        self.m32(r)
    }
}
