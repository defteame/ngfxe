// SPDX-License-Identifier: MPL-2.0

//! **The D unit's memory arithmetic** (`ngfxe_cpu_c55x::unit::d::mem` registers its rows): `ADD`/`SUB` of a memory
//! operand (shifted, unsigned, with CARRY/BORROW, `dbl(Lmem)`, `dual(Lmem)`, `Xmem` and `Ymem`), `ADDSUB`/`SUBADD`,
//! `SUBC`.

use super::*;

/// The D unit's memory arithmetic, an arm each; [`Unmade::Elsewhere`] for a row of another unit's.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, acs, acd, .. } = d;
    let made: Translated<()> = match bits {
        // ADD/SUB Smem << #16, [ACx,] ACy
        "11011110 MMMMMMMM ssdd0100" | "11011110 MMMMMMMM ssdd0101" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            let a = ac(t, acs);
            let v = dp::w40(t, w, m.sxmd);
            let sub = bits.ends_with("0101");
            let rule = if sub { Carry::ClearOnly } else { Carry::SetOnly };
            shift_add(t, acd, a, v, Val::C(16), sub, rule, m)
        }
        // ADD/SUB Smem << Tx, [ACx,] ACy
        "11011101 MMMMMMMM ssddtt00" | "11011101 MMMMMMMM ssddtt01" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            let (n, sat) = count_t(t, o, m.c54cm)?;
            dp::flag_overflow(t, acd, sat)?;
            let a = ac(t, acs);
            let v = dp::w40(t, w, m.sxmd);
            shift_add(t, acd, a, v, n, bits.ends_with("01"), Carry::Update, m)
        }
        // ADD/SUB [uns(]Smem[)] << #SHIFTW, [ACx,] ACy
        "11111001 MMMMMMMM uxhhhhhh ssdd00xx" | "11111001 MMMMMMMM uxhhhhhh ssdd01xx" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            let v = if o.f(b'u') == 1 {
                t.b.zext(w, 16)
            } else {
                dp::w40(t, w, m.sxmd)
            };
            let a = ac(t, acs);
            shift_add(
                t,
                acd,
                a,
                v,
                Val::C(i64::from(o.fs(b'h'))),
                bits.ends_with("01xx"),
                Carry::Update,
                m,
            )
        }
        // ADD dbl(Lmem), [ACx,] ACy; SUB dbl(Lmem), …; SUB ACx, dbl(Lmem), ACy
        "11101101 MMMMMMMM ssdd000x" | "11101101 MMMMMMMM ssdd001x" | "11101101 MMMMMMMM ssdd010x" => {
            let m = dm_of(t)?;
            if m.c54cm && m.c16 {
                return Err(no("C16 under C54CM").into());
            }
            let (hi, lo) = lword(t, o)?;
            let h = t.b.shl(hi, 16);
            let v = t.b.or(h, lo);
            let v = dp::sx32(t, v, m.sxmd);
            let b = t.b.and(v, Val::C(M40));
            let a = ac(t, acs);
            match &bits[22..25] {
                "000" => dp::add(t, acd, a, b, Val::C(0), m, Carry::Update),
                "001" => dp::sub(t, acd, a, b, Val::C(0), m, Carry::Update),
                _ => dp::sub(t, acd, b, a, Val::C(0), m, Carry::Update),
            }
        }
        // the dual 16-bit rows: ADD/SUB dual(Lmem), … (`dual_lmem`)
        "11101110 MMMMMMMM ssdd000x"
        | "11101110 MMMMMMMM ssdd001x"
        | "11101110 MMMMMMMM ssdd010x"
        | "11101110 MMMMMMMM ttdd011x"
        | "11101110 MMMMMMMM ttdd100x"
        | "11101110 MMMMMMMM ttdd101x"
        | "11101110 MMMMMMMM ttdd110x"
        | "11101110 MMMMMMMM ttdd111x" => {
            let (hw, lw) = lword(t, o)?;
            let m = dm_of(t)?;
            let mh = dp::sx16(t, hw, m.sxmd);
            let ml = t.b.sext(lw, 16);
            let code = &bits[22..25];
            let (a, b, ops) = match code {
                "000" | "001" | "010" => {
                    let acc = ac(t, acs);
                    let h = acc_hi(t, acc);
                    let l = t.b.sext(acc, 16);
                    let ops = if code == "000" { [false, false] } else { [true, true] };
                    if code == "010" {
                        ((mh, ml), (h, l), ops)
                    } else {
                        ((h, l), (mh, ml), ops)
                    }
                }
                _ => {
                    let tf = Field::T[o.f(b't') as usize & 3];
                    let tv = t.rd(tf);
                    let h = dp::sx16(t, tv, m.sxmd);
                    let l = t.b.sext(tv, 16);
                    match code {
                        "011" => ((h, l), (mh, ml), [true, true]),
                        "100" => ((mh, ml), (h, l), [false, false]),
                        "101" => ((mh, ml), (h, l), [true, true]),
                        "110" => ((mh, ml), (h, l), [false, true]),
                        _ => ((mh, ml), (h, l), [true, false]),
                    }
                }
            };
            dual16(t, acd, (a.0, b.0, ops[0]), (a.1, b.1, ops[1]), m)
        }
        // ADDSUB / SUBADD Tx, Smem, ACx (`dual_smem`)
        "11011110 MMMMMMMM ttdd1000" | "11011110 MMMMMMMM ttdd1001" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            let tf = Field::T[o.f(b't') as usize & 3];
            let tv = t.rd(tf);
            let (wh, wl) = (dp::sx16(t, w, m.sxmd), t.b.sext(w, 16));
            let (th, tl) = (dp::sx16(t, tv, m.sxmd), t.b.sext(tv, 16));
            let sub_first = bits.ends_with("1001");
            dual16(t, acd, (wh, th, sub_first), (wl, tl, !sub_first), m)
        }
        // SUBC Smem, [ACx,] ACy
        "11011110 MMMMMMMM ssdd0011" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            let a = ac(t, acs);
            let s = dp::sx16(t, w, m.sxmd);
            let s = t.b.shl(s, 15);
            let b = t.b.and(s, Val::C(M40));
            let c = dp::carry_sub(t, a, b, Val::C(0), false);
            t.set_flag(Mode::Carry, c)?;
            let (va, vb) = (dp::val(t, a), dp::val(t, b));
            let d = t.b.sub(va, vb);
            let f = dp::fits(t, d, false);
            let ovf = t.b.not1(f);
            dp::flag_overflow(t, acd, ovf)?;
            let dp_ = t.b.and(d, Val::C(M40));
            let b39 = t.b.shru(dp_, 39);
            let b39 = t.b.and(b39, Val::C(1));
            let x1 = t.b.shl(dp_, 1);
            let x1 = t.b.add(x1, Val::C(1));
            let x2 = t.b.shl(a, 1);
            let r = t.b.select(b39, x2, x1);
            acc_set(t, acd, r);
            Ok(())
        }
        // ADD/SUB Xmem, Ymem, ACx (`mem::xy`): (Xmem << #16) +/- (Ymem << #16)
        "10000001 mmmmmmnn nnnn00dd" | "10000001 mmmmmmnn nnnn01dd" => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let (xv, yv) = (t.read(ax), t.read(ay));
            let m = dm_of(t)?;
            let v = dp::w40(t, xv, m.sxmd);
            let (sh, _) = dp::sfts(t, v, 16, m.m40_c54(), m.sxmd)?;
            let a = dp::stage(t, acd, sh, m.m40, m.satd, !m.c54cm)?;
            let w = dp::w40(t, yv, m.sxmd);
            shift_add(t, acd, a, w, Val::C(16), bits.ends_with("01dd"), Carry::Update, m)
        }
        // SUB ACx, Smem << #16, ACy (`mem::sub_acc_smem_16`): ACy = (Smem << #16) - ACx
        "11011110 MMMMMMMM ssdd0110" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            let a = ac(t, acs);
            let v = dp::w40(t, w, m.sxmd);
            let (sh, _) = dp::sfts(t, v, 16, m.m40_c54(), m.sxmd)?;
            let b = dp::stage(t, acd, sh, m.m40, m.satd, !m.c54cm)?;
            dp::sub(t, acd, b, a, Val::C(0), m, Carry::Update)
        }
        // ADD/SUB [uns(]Smem[)], [CARRY/BORROW,] [ACx,] ACy (`mem::smem_uns`)
        "11011111 MMMMMMMM ssdd100u"
        | "11011111 MMMMMMMM ssdd101u"
        | "11011111 MMMMMMMM ssdd110u"
        | "11011111 MMMMMMMM ssdd111u" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            let b = if o.f(b'u') == 1 {
                t.b.zext(w, 16)
            } else {
                dp::w40(t, w, m.sxmd)
            };
            let sub = bits.ends_with("101u") || bits.ends_with("111u");
            let with_carry = bits.ends_with("100u") || bits.ends_with("101u");
            let a = ac(t, acs);
            let c = if with_carry { t.flag(Mode::Carry) } else { Val::C(0) };
            if sub {
                let borrow = if with_carry { t.b.eqz(c) } else { Val::C(0) };
                dp::sub(t, acd, a, b, borrow, m, Carry::Update)
            } else {
                dp::add(t, acd, a, b, c, m, Carry::Update)
            }
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
