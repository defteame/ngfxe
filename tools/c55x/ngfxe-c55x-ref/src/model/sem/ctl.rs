// SPDX-License-Identifier: MPL-2.0

//! Branches, calls, returns, the repeat instructions, the software interrupts, `idle`, `reset` and execute
//! conditionally (SPRU375G pp. 5-66..5-87, 5-111, 5-159..5-165, 5-172, 5-346..5-375, 5-411..5-418). Each row only
//! evaluates its condition and records a [`Flow`]; the packet's control flow is applied after its writes.

use crate::fault::Fault;
use crate::model::alu;
use crate::model::ctx::{Ctx, Flow, R};
use crate::model::regs::{Reg, fcode};
use crate::model::status::Flag;
use crate::shared::Sym;

/// Evaluates a condition field (SPRU375G Table 1-3 pp. 1-7..1-8; Table 6-2 pp. 6-17..6-18). A register is compared
/// with 0: an accumulator on bits 31-0 (M40 = 0) or 39-0 (M40 = 1, or C54CM = 1 "as if M40 was set to 1"), an A-unit
/// register on 16 bits. `overflow(ACx)` and `!overflow(ACx)` clear ACOVx ("when this condition is used, the
/// corresponding ACOVx is cleared to 0"). A reserved code stops, or is true under the `reserved_cond_true` knob.
///
/// # Errors
/// A reserved code with the knob off.
pub fn cond(c: &mut Ctx<'_>, code: u32) -> R<bool> {
    let group = (code >> 4) & 7;
    let low = code & 0xF;
    let reserved = |c: &Ctx<'_>| -> R<bool> {
        if c.cfg.knobs.reserved_cond_true {
            Ok(true)
        } else {
            Err(c.undef("a reserved condition code (Table 6-2 pp. 6-17..6-18)"))
        }
    };
    if group <= 5 {
        let r = fcode(low);
        let v: i128 = match r {
            Reg::Ac(n) => {
                let m = c.modes();
                let width = if m.m40 || m.c54cm { 40 } else { 32 };
                i128::from(alu::sx(c.ac(u32::from(n)), width))
            }
            _ => i128::from(c.r16(r) as i16),
        };
        return Ok(match group {
            0 => v == 0,
            1 => v != 0,
            2 => v < 0,
            3 => v <= 0,
            4 => v > 0,
            _ => v >= 0,
        });
    }
    let neg = group == 7;
    let (t1, t2) = (c.flag(Flag::Tc1), c.flag(Flag::Tc2));
    Ok(match low {
        0..=3 => {
            let f = Flag::Acov(low as u8);
            let ov = c.flag(f);
            c.set_flag(f, false);
            ov != neg
        }
        4 => t1 != neg,
        5 => t2 != neg,
        6 => c.flag(Flag::Carry) != neg,
        7 => return reserved(c),
        8..=11 => {
            let (a, b) = (if low & 2 == 0 { t1 } else { !t1 }, if low & 1 == 0 { t2 } else { !t2 });
            if neg { a || b } else { a && b }
        }
        _ => {
            if !neg {
                return reserved(c);
            }
            let (a, b) = (if low & 2 == 0 { t1 } else { !t1 }, if low & 1 == 0 { t2 } else { !t2 });
            a ^ b
        }
    })
}

/// A relative target: the end of the packet plus a signed or unsigned offset [S: the offset counts from the
/// instruction that follows; within a pair, from the end of the pair].
fn rel(c: &Ctx<'_>, off: i64) -> u32 {
    (i64::from(c.next) + off) as u32 & 0xFF_FFFF
}

/// The signed label of `bits` bits of `goto L7`, `goto L16` and `call L16`, sign-extended (the mutation tests'
/// BranchSign, the `faults` feature only, zero-extends it).
fn label(c: &Ctx<'_>, bits: u32) -> i64 {
    let v = u64::from(c.f(Sym::LSig, 0));
    if c.cfg.fault(Fault::BranchSign) {
        v as i64
    } else {
        alu::sx(v, bits)
    }
}

pub(super) fn run(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // while (cond && (RPTC < k8)) repeat (p. 5-357): the condition is tested before each iteration
        1 => {
            let (code, k) = (c.f(Sym::Cond, 0), c.f(Sym::KUns, 0));
            c.flow(Flow::RepeatCond(code as u8, k as u8))?;
        }
        // if (cond) return (p. 5-370)
        2 => {
            if cond(c, c.f(Sym::Cond, 0))? {
                c.flow(Flow::Return)?;
            }
        }
        // if (cond) goto L8 (p. 5-68)
        3 => {
            let l = alu::sx(u64::from(c.f(Sym::LSig, 0)), 8);
            if cond(c, c.f(Sym::Cond, 0))? {
                let t = rel(c, l);
                c.flow(Flow::Goto(t))?;
            }
        }
        // goto L16, call L16 (pp. 5-72, 5-85)
        4 | 5 => {
            let l = label(c, 16);
            let t = rel(c, l);
            c.flow(if row == 4 { Flow::Goto(t) } else { Flow::Call(t) })?;
        }
        // repeat(k16), repeat(k8) (p. 5-361)
        6 | 98 => {
            let k = c.f(Sym::KUns, 0) as u16;
            c.flow(Flow::Repeat(k))?;
        }
        // blockrepeat{} (p. 5-354), localrepeat{} (p. 5-347): REA = the end of the instruction plus l [S]
        7 | 97 => {
            let l = i64::from(c.f(Sym::LUns, 0));
            let rea = rel(c, l);
            c.flow(Flow::Block(rea, row == 97))?;
        }
        // repeat(CSR) (p. 5-363)
        90 => {
            let n = c.st.csr;
            c.flow(Flow::Repeat(n))?;
        }
        // repeat(CSR), CSR += TAx / += k4 / -= k4 (pp. 5-365..5-369): RPTC takes the old CSR (address phase), CSR
        // changes in the execute phase
        91..=93 => {
            let n = c.st.csr;
            let d: u16 = match row {
                91 => c.r16(c.freg(Sym::Fsss, 0)),
                92 => c.f(Sym::KUns, 0) as u16,
                _ => (c.f(Sym::KUns, 0) as u16).wrapping_neg(),
            };
            c.set(Reg::Csr, u64::from(n.wrapping_add(d)));
            c.flow(Flow::Repeat(n))?;
        }
        // return, return_int (pp. 5-372, 5-374)
        94 => c.flow(Flow::Return)?,
        95 => c.flow(Flow::ReturnInt)?,
        // goto L7 (p. 5-72)
        96 => {
            let l = label(c, 7);
            let t = rel(c, l);
            c.flow(Flow::Goto(t))?;
        }
        // if (cond) goto l4 (p. 5-67): l4 unsigned
        133 => {
            let l = i64::from(c.f(Sym::LUns, 0));
            if cond(c, c.f(Sym::Cond, 0))? {
                let t = rel(c, l);
                c.flow(Flow::Goto(t))?;
            }
        }
        // if (cond) goto P24, if (cond) call P24 (pp. 5-69, 5-81)
        134 | 135 => {
            let p = c.f(Sym::PAbs, 0) & 0xFF_FFFF;
            if cond(c, c.f(Sym::Cond, 0))? {
                c.flow(if row == 134 { Flow::Goto(p) } else { Flow::Call(p) })?;
            }
        }
        // goto P24, call P24 (pp. 5-73, 5-86)
        136 | 137 => {
            let p = c.f(Sym::PAbs, 0) & 0xFF_FFFF;
            c.flow(if row == 136 { Flow::Goto(p) } else { Flow::Call(p) })?;
        }
        // if (cond) goto L16, if (cond) call L16 (pp. 5-68, 5-79)
        138 | 139 => {
            let l = alu::sx(u64::from(c.f(Sym::LSig, 0)), 16);
            if cond(c, c.f(Sym::Cond, 0))? {
                let t = rel(c, l);
                c.flow(if row == 138 { Flow::Goto(t) } else { Flow::Call(t) })?;
            }
        }
        // compare (uns(src RELOP K8)) goto L8 (p. 5-111)
        140 => {
            let src = c.freg(Sym::Fsss, 0);
            let (relop, uns) = (c.f(Sym::Relop, 0), c.f(Sym::Uns, 0) == 1);
            let k = c.f(Sym::KSig, 0);
            let l = alu::sx(u64::from(c.f(Sym::LSig, 0)), 8);
            let (a, b): (i128, i128) = match src {
                Reg::Ac(n) => {
                    let m = c.modes();
                    let width = if m.m40 || m.c54cm { 40 } else { 32 };
                    let v = c.ac(u32::from(n));
                    if uns {
                        (i128::from(v & ((1u64 << width) - 1)), i128::from(k))
                    } else {
                        (i128::from(alu::sx(v, width)), i128::from(alu::sx(u64::from(k), 8)))
                    }
                }
                _ => {
                    let v = c.r16(src);
                    if uns {
                        (i128::from(v), i128::from(k))
                    } else {
                        (i128::from(v as i16), i128::from(alu::sx(u64::from(k), 8)))
                    }
                }
            };
            let taken = match relop {
                0 => a == b,
                1 => a < b,
                2 => a >= b,
                _ => a != b,
            };
            if taken {
                let t = rel(c, l);
                c.flow(Flow::Goto(t))?;
            }
        }
        // idle (p. 5-172)
        168 => c.flow(Flow::Idle)?,
        // goto ACx, call ACx (pp. 5-71, 5-84): ACx(23-0)
        213 | 214 => {
            let t = (c.ac(c.f(Sym::AccSrc, 0)) & 0xFF_FFFF) as u32;
            c.flow(if row == 213 { Flow::Goto(t) } else { Flow::Call(t) })?;
        }
        // reset, intr(k5), trap(k5) (pp. 5-413, 5-411, 5-417)
        215 => c.flow(Flow::SoftReset)?,
        216 | 217 => {
            let k = c.f(Sym::KUns, 0) as u8;
            c.flow(Flow::Intr(k, row == 216))?;
        }
        // if (cond) execute(AD_unit / D_unit) (pp. 5-160, 5-163), every placement
        218 | 219 | 225..=228 => {
            let ad = matches!(row, 218 | 225 | 227);
            let v = cond(c, c.f(Sym::Cond, 0))?;
            c.flow(Flow::Xcc(ad, v))?;
        }
        // the qualifiers never execute alone (the packet rules reject them)
        220..=224 => return Err(c.undef("a qualifier executed as an instruction")),
        // if (ARn_mod != #0) goto L16 (p. 5-74): the premodified (or unmodified) ARn compared with 0
        393 => {
            let v = c
                .smem()?
                .compared
                .ok_or_else(|| c.undef("ARn_mod without an AR operand"))?;
            let l = alu::sx(u64::from(c.f(Sym::LSig, 0)), 16);
            if v != 0 {
                let t = rel(c, l);
                c.flow(Flow::Goto(t))?;
            }
        }
        _ => return Err(c.undef("ctl: row not handled")),
    }
    Ok(())
}
