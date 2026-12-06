// SPDX-License-Identifier: MPL-2.0

//! The conditions of the `cond` field (SPRU374G Table 1-3 for their meaning, Table 6-2 for their seven-bit codes)
//! \[C:doc\]:
//!
//! | Code | Condition |
//! |---|---|
//! | `000 FSSS` … `101 FSSS` | `src == #0`, `!=`, `<`, `<=`, `>`, `>=`: an accumulator by M40 (bits 31–0 signed, or 39–0; as M40 = 1 when C54CM = 1, SPRU374G p. 5-91), a T or AR register as 16-bit signed |
//! | `110 00xx` / `111 00xx` | `overflow(ACx)` / `!overflow(ACx)`: ACOVx, which the test clears |
//! | `110 0100`–`0110` / `111 …` | `TC1`, `TC2`, `CARRY` and their negations |
//! | `110 10xx` | `TC1 & TC2` and the three negated forms |
//! | `111 10xx`, `111 11xx` | `|` and `^` of TC1 and TC2 and the negated forms |
//!
//! Every other code (`110 0111`, `110 11xx`, `111 0111`) is reserved. Under revision 2's page model it stops
//! ([`Stop::Condition`]). Under the Lead3's it is true: "if the condition code is undefined, the conditional
//! instruction assumes the condition is true" (US 6,658,578 Table 61's note \[R\], a delta source for the Lead3; no
//! build uses a reserved code). The N-version reference does the same (its `reserved_cond_true` knob).

use crate::bus::C55xBus;
use crate::config::PageModel;
use crate::exec::Exec;
use crate::regs::{Reg, sext40};
use crate::status::Mode;
use crate::stop::Stop;

/// A comparison of a register with zero (`src RELOP #0`: groups `000` to `101`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relop {
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `<`.
    Lt,
    /// `<=`.
    Le,
    /// `>`.
    Gt,
    /// `>=`.
    Ge,
}

impl Relop {
    /// Whether `s RELOP #0` holds.
    #[must_use]
    pub const fn holds(self, s: i64) -> bool {
        match self {
            Relop::Eq => s == 0,
            Relop::Ne => s != 0,
            Relop::Lt => s < 0,
            Relop::Le => s <= 0,
            Relop::Gt => s > 0,
            Relop::Ge => s >= 0,
        }
    }
}

/// How TC1 and TC2 combine (`110 10xx`, `111 10xx`, `111 11xx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcOp {
    /// `&`.
    And,
    /// `|`.
    Or,
    /// `^`.
    Xor,
}

/// A decoded condition code (the table above), as [`eval`] and the translator (`ngfxe-xlat-c55x`) evaluate it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    /// `src RELOP #0`.
    Compare(Reg, Relop),
    /// `overflow(ACx)` (`!overflow(ACx)` when negated).
    Overflow(u8, bool),
    /// TC1 (`!TC1` when negated).
    Tc1(bool),
    /// TC2 (`!TC2` when negated).
    Tc2(bool),
    /// CARRY (`!CARRY` when negated).
    Carry(bool),
    /// TC1 and TC2, each negated where its flag says, combined.
    Tcs {
        /// TC1 negated.
        not1: bool,
        /// TC2 negated.
        not2: bool,
        /// How they combine.
        op: TcOp,
    },
    /// A reserved code.
    Reserved,
}

impl Cond {
    /// The condition code `code` (its low seven bits) decoded.
    #[must_use]
    #[inline(always)]
    pub const fn decode(code: u32) -> Cond {
        let c = (code & 0x7F) as u8;
        let (group, low) = (c >> 4, c & 0x0F);
        if group <= 5 {
            let op = match group {
                0 => Relop::Eq,
                1 => Relop::Ne,
                2 => Relop::Lt,
                3 => Relop::Le,
                4 => Relop::Gt,
                _ => Relop::Ge,
            };
            return Cond::Compare(Reg::of(low as u32), op);
        }
        let neg = group == 7;
        let (not1, not2) = (low & 2 != 0, low & 1 != 0);
        match low {
            0..=3 => Cond::Overflow(low, neg),
            4 => Cond::Tc1(neg),
            5 => Cond::Tc2(neg),
            6 => Cond::Carry(neg),
            8..=11 => Cond::Tcs {
                not1,
                not2,
                op: if neg { TcOp::Or } else { TcOp::And },
            },
            12..=15 if neg => Cond::Tcs {
                not1,
                not2,
                op: TcOp::Xor,
            },
            _ => Cond::Reserved,
        }
    }
}

/// Evaluates condition `code` (its seven bits).
///
/// # Errors
/// [`Stop::Condition`] for a reserved code under revision 2's page model.
pub fn eval<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, code: u32) -> Result<bool, Stop> {
    Ok(match Cond::decode(code) {
        Cond::Compare(src, op) => {
            let s: i64 = match src {
                Reg::Ac(n) => {
                    let v = x.r().ac(n);
                    if x.mode(Mode::M40) || x.mode(Mode::C54cm) {
                        sext40(v)
                    } else {
                        i64::from(v as u32 as i32)
                    }
                }
                r => i64::from(x.r().reg16(r) as i16),
            };
            op.holds(s)
        }
        Cond::Overflow(n, neg) => {
            let m = Mode::acov(n);
            let ov = x.mode(m);
            x.set_mode(m, false);
            ov != neg
        }
        Cond::Tc1(neg) => x.mode(Mode::Tc1) != neg,
        Cond::Tc2(neg) => x.mode(Mode::Tc2) != neg,
        Cond::Carry(neg) => x.mode(Mode::Carry) != neg,
        Cond::Tcs { not1, not2, op } => {
            let (a, b) = (x.mode(Mode::Tc1) != not1, x.mode(Mode::Tc2) != not2);
            match op {
                TcOp::And => a & b,
                TcOp::Or => a | b,
                TcOp::Xor => a ^ b,
            }
        }
        Cond::Reserved if x.cfg().page == PageModel::Lead3Mdp => true,
        Cond::Reserved => return Err(Stop::Condition((code & 0x7F) as u8)),
    })
}

#[cfg(test)]
mod tests {
    use super::{Cond, Relop, TcOp};
    use crate::regs::Reg;

    /// Every code decodes by its group and low bits, and exactly the table's reserved codes are reserved.
    #[test]
    fn every_code_decodes_by_its_group() {
        let mut reserved = alloc::vec::Vec::new();
        for c in 0..0x80u32 {
            let (group, low) = (c >> 4, c & 0x0F);
            match Cond::decode(c | 0x80) {
                Cond::Compare(r, op) => {
                    assert!(group <= 5);
                    assert_eq!(r, Reg::of(low));
                    let ops = [Relop::Eq, Relop::Ne, Relop::Lt, Relop::Le, Relop::Gt, Relop::Ge];
                    assert_eq!(op, ops[group as usize]);
                }
                Cond::Overflow(n, neg) => assert!(group >= 6 && u32::from(n) == low && low <= 3 && neg == (group == 7)),
                Cond::Tc1(neg) | Cond::Tc2(neg) | Cond::Carry(neg) => {
                    assert!(group >= 6 && (4..=6).contains(&low) && neg == (group == 7));
                }
                Cond::Tcs { not1, not2, op } => {
                    assert!(group >= 6 && low >= 8 && not1 == (low & 2 != 0) && not2 == (low & 1 != 0));
                    let want = match (group, low >= 12) {
                        (6, false) => TcOp::And,
                        (7, false) => TcOp::Or,
                        _ => TcOp::Xor,
                    };
                    assert_eq!(op, want, "{c:#x}");
                }
                Cond::Reserved => reserved.push(c),
            }
        }
        assert_eq!(reserved, [0x67, 0x6C, 0x6D, 0x6E, 0x6F, 0x77]);
    }
}
