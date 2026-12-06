// SPDX-License-Identifier: MPL-2.0

//! **The D unit's special rows** (`ngfxe_cpu_c55x::unit::d::special` registers them): `MAXDIFF`/`MINDIFF`, `SAT`,
//! `ROUND`, `EXP`, `MANT::NEXP`, `BCNT`, `BFXTR`/`BFXPA`.

use super::*;
use ngfxe_xlat::ir::Un;

/// `EXP ACx, Tx`; `MANT ACx, ACy :: NEXP ACx, Tx`; `BCNT ACx, ACy, TCx, Tx`.
fn exponent<B: C55xBus>(t: &mut Tx, o: &Op<B>, bits: &str, acs: u8, acd: u8) -> Translated<()> {
    let a = ac(t, acs);
    let v = t.b.and(a, Val::C(M40));
    let tn = o.f(b'T') as u8;
    if bits == "0001000E xxss1010 aaTTxxxq" {
        let b = ac(t, o.f(b'a') as u8);
        let x = t.b.and(v, b);
        let n = t.b.un(Un::Popcnt, x);
        set_t(t, tn, n);
        let odd = t.b.and(n, Val::C(1));
        return t.set_flag(tc(o.f(b'q')), odd);
    }
    // `special::leading`: the sign bits after bit 39, the zeros under bit 39 of the value or its complement
    let b39 = t.b.shru(v, 39);
    let inv = t.b.xor(v, Val::C(M40));
    let tt = t.b.select(b39, inv, v);
    let s = t.b.shl(tt, 24);
    let c = t.b.un(Un::Clz, s);
    let big = t.b.bin(ngfxe_xlat::ir::Bin::GtU, c, Val::C(40));
    let c = t.b.select(big, Val::C(40), c);
    let lead = t.b.sub(c, Val::C(1));
    let z = t.b.eqz(v);
    if bits == "0001000E xxss1000 xxTTxxxx" {
        let e = t.b.sub(lead, Val::C(8));
        let e = t.b.select(z, Val::C(0), e);
        set_t(t, tn, e);
        return Ok(());
    }
    // MANT::NEXP: Tx = 8 - leading (8000h for 0); ACy the value shifted by leading - 8 (left with 0 in, right with bit
    // 39 extended)
    let e = t.b.sub(Val::C(8), lead);
    let e = t.b.select(z, Val::C(0x8000), e);
    let sv = dp::val(t, v);
    let up = t.b.sub(lead, Val::C(8));
    let l = t.b.bin(ngfxe_xlat::ir::Bin::Shl, sv, up);
    let dn = t.b.sub(Val::C(8), lead);
    let r = t.b.bin(ngfxe_xlat::ir::Bin::ShrS, sv, dn);
    let ge = t.b.ge_s(lead, Val::C(8));
    let mant = t.b.select(ge, l, r);
    let mant = t.b.select(z, Val::C(0), mant);
    acc_set(t, acd, mant);
    set_t(t, tn, e);
    Ok(())
}

/// The D unit's special rows, an arm each; [`Unmade::Elsewhere`] for a row of another unit's.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, acs, acd, .. } = d;
    let made: Translated<()> = match bits {
        // MAXDIFF / MINDIFF ACx, ACy, ACz, ACw (`diff_dual`)
        "0001000E ddss1100 aabbxxxx" | "0001000E ddss1110 aabbxxxx" /* not-a-model-name: an opcode bit pattern */ => {
            let max = bits.contains("1100 aabb"); // not-a-model-name: an opcode bit pattern
            let (z, w) = (acd, o.f(b'b') as u8);
            dp::two_results(z, w)?;
            let m = dm_of(t)?;
            let (ax, ay) = (ac(t, acs), ac(t, o.f(b'a') as u8));
            let (hy, hx) = (acc_hi(t, ay), acc_hi(t, ax));
            let (ly, lx) = (t.b.sext(ay, 16), t.b.sext(ax, 16));
            dual16(t, w, (hy, hx, true), (ly, lx, true), m)?;
            let pick = |t: &mut Tx, a: Val, b: Val| if max { t.b.gts(a, b) } else { t.b.lts(a, b) };
            let (h16x, h16y) = {
                let x = t.b.shru(ax, 16);
                let y = t.b.shru(ay, 16);
                (t.b.sext(x, 16), t.b.sext(y, 16))
            };
            let take_hi = pick(t, h16x, h16y);
            let take_lo = pick(t, lx, ly);
            // TRN0, TRN1: the decision (0 for ACx) shifted in from bit 15
            for (k, take) in [(0usize, take_hi), (1usize, take_lo)] {
                let f = Field::TRN[k];
                let old = t.rd(f);
                let sh = t.b.shru(old, 1);
                let bit = t.b.not1(take);
                let bit = t.b.shl(bit, 15);
                let v = t.b.or(sh, bit);
                t.wr(f, v);
            }
            let zh = t.b.select(take_hi, ax, ay);
            let zh = t.b.and(zh, Val::C(0xFF_FFFF_0000));
            let zl = t.b.select(take_lo, ax, ay);
            let zl = t.b.and(zl, Val::C(0xFFFF));
            let r = t.b.or(zh, zl);
            acc_set(t, z, r);
            Ok(())
        }
        // SAT[R] [ACx,] ACy: rounded with R, saturated to 32 bits whatever M40 and SATD
        "0101010E ddss110r" => {
            let m = dm_of(t)?;
            let rnd = o.f(b'r') == 1;
            let a = ac(t, acs);
            let v = dp::val(t, a);
            // the low half-word cleared after it (outside C54CM): bits 16 and up alone
            let v = match (rnd, m.c54cm) {
                (true, false) => dp::round_hi(t, v, m.rdm),
                (true, true) => dp::round_add(t, v, m.rdm),
                (false, _) => v,
            };
            let (p, _) = dp::checked(t, acd, v, false, true)?;
            let p = if rnd && !m.c54cm {
                t.b.and(p, Val::C(!0xFFFF & M40))
            } else {
                p
            };
            acc_set(t, acd, p);
            Ok(())
        }
        // ROUND [ACx,] ACy
        "0101010E ddss101r" => {
            let m = dm_of(t)?;
            let a = ac(t, acs);
            let v = dp::val(t, a);
            let rnd = o.f(b'r') == 1;
            dp::finish_r(t, acd, v, m.m40, m.satd, rnd.then_some(m.rdm), !m.c54cm)
        }
        // EXP ACx, Tx; MANT ACx, ACy :: NEXP ACx, Tx; BCNT ACx, ACy, TCx, Tx (`special::exp`, `mant_nexp`, `bcnt`)
        "0001000E xxss1000 xxTTxxxx" | "0001000E ddss1001 xxTTxxxx" | "0001000E xxss1010 aaTTxxxq" => {
            exponent(t, o, bits, acs, acd)
        }
        // BFXTR, BFXPA k16, ACx, dst (`special::bitfield`)
        "01110110 kkkkkkkk kkkkkkkk DDDD00ss" | "01110110 kkkkkkkk kkkkkkkk DDDD01ss" => {
            let expand = bits.ends_with("01ss");
            let mask = o.f(b'k') as u16;
            let a = ac(t, acs);
            let src = t.b.zext(a, 16);
            let mut acc = Val::C(0);
            let mut j = 0i64;
            for i in 0..16i64 {
                if mask >> i & 1 == 0 {
                    continue;
                }
                let (from, to) = if expand { (j, i) } else { (i, j) };
                let b = t.b.shru(src, from);
                let b = t.b.and(b, Val::C(1));
                let b = t.b.shl(b, to);
                acc = t.b.or(acc, b);
                j += 1;
            }
            set_reg(t, Reg::of(o.f(b'D')), acc);
            Ok(())
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
