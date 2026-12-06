// SPDX-License-Identifier: MPL-2.0

//! **The D unit's shifter** (`ngfxe_cpu_c55x::unit::d::shift` registers its rows): `SFTS`, `SFTSC`, `SFTL`, `SFTCC`,
//! `ROL`/`ROR`, an accumulator shifted into an add, a subtract or a logic operation, a constant shifted into an
//! accumulator.

use super::*;

/// A shifted value `v` to accumulator `n`: under C54CM = 1 its pattern as it stands, else by M40 and SATD
/// (`dp::finish`).
fn finish_c54(t: &mut Tx, n: u8, v: Val, m: Dm) -> Translated<()> {
    if m.c54cm {
        let p = dp::pat(t, v);
        acc_set(t, n, p);
        Ok(())
    } else {
        dp::finish(t, n, v, m.m40, m.satd)
    }
}

/// [`finish_c54`] for a left shift past 23 by its parts (`dp::sfts_wide`'s `x`, `low` and its count `k`): under
/// C54CM = 1 the low bits' pattern, else `dp::finish_wide`.
fn finish_wide_c54(t: &mut Tx, n: u8, x: Val, low: Val, k: i32, m: Dm) -> Translated<()> {
    if m.c54cm {
        let p = dp::pat(t, low);
        acc_set(t, n, p);
        Ok(())
    } else {
        dp::finish_wide(t, n, x, low, k, m.m40, m.satd)
    }
}

/// The D unit's shifter rows, an arm each; [`Unmade::Elsewhere`] for a row of another unit's.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded {
        bits,
        acs,
        acd,
        src,
        dst,
    } = d;
    let made: Translated<()> = match bits {
        // SFTS ACx, #SHIFTW, ACy; SFTS ACx, Tx, ACy
        "0001000E ddss0101 xxhhhhhh" | "0101110E ddsstt01" => {
            let m = dm_of(t)?;
            let (n, sat) = if bits.starts_with("0001000E") {
                (Val::C(i64::from(o.fs(b'h'))), Val::C(0))
            } else {
                count_t(t, o, m.c54cm)?
            };
            let v = ac(t, acs);
            if let Val::C(k @ 24..=31) = n {
                // a left shift past 23: its exact value by its parts
                let (x, low, _) = dp::sfts_wide(t, v, k as i32, m.m40_c54(), m.sxmd);
                return Ok(finish_wide_c54(t, acd, x, low, k as i32, m)?);
            }
            let (sh, _) = dp::sfts_dyn(t, v, n, m.m40_c54(), m.sxmd)?;
            dp::flag_overflow(t, acd, sat)?;
            finish_c54(t, acd, sh, m)
        }
        // ADD/SUB ACx << #SHIFTW, ACy; ADD/SUB ACx << Tx, ACy
        "0001000E ddss0011 xxhhhhhh" | "0001000E ddss0100 xxhhhhhh" | "0101101E ddsstt00" | "0101101E ddsstt01" => {
            let m = dm_of(t)?;
            let sub = bits.ends_with("0100 xxhhhhhh") || bits.ends_with("tt01");
            let (n, sat) = if bits.starts_with("0001000E") {
                (Val::C(i64::from(o.fs(b'h'))), Val::C(0))
            } else {
                count_t(t, o, m.c54cm)?
            };
            let (a, v) = (ac(t, acd), ac(t, acs));
            dp::flag_overflow(t, acd, sat)?;
            shift_add(t, acd, a, v, n, sub, Carry::Update, m)
        }
        // AND/OR/XOR ACx << #SHIFTW, ACy (logical, by M40)
        "0001000E ddss0000 xxhhhhhh" | "0001000E ddss0001 xxhhhhhh" | "0001000E ddss0010 xxhhhhhh" => {
            let m = dm_of(t)?;
            let f = match &bits[13..17] {
                "0000" => Bit::And,
                "0001" => Bit::Or,
                _ => Bit::Xor,
            };
            let v = ac(t, acs);
            let (sh, _) = dp::sftl(t, v, o.fs(b'h'), m.m40_c54(), false);
            let d = ac(t, acd);
            let r = apply(t, f, d, sh);
            acc_set(t, acd, r);
            Ok(())
        }
        // ROL BitOut, src, BitIn, dst; ROR BitIn, src, BitOut, dst
        "0001001E SSSSxx11 DDDD0xio" | "0001001E SSSSxx11 DDDD1xio" => {
            let left = bits.contains("DDDD0");
            let m40 = t.mode(Mode::M40)?;
            let sel = |v: u32| if v & 1 == 0 { Mode::Carry } else { Mode::Tc2 };
            let bin = t.flag(sel(o.f(b'i')));
            let (v, top) = match dst {
                Reg::Ac(_) => {
                    let v = match src {
                        Reg::Ac(n) => ac(t, n),
                        r => reg16(t, r),
                    };
                    if m40 {
                        (v, 39)
                    } else {
                        (t.b.and(v, Val::C(dp::M32)), 31)
                    }
                }
                _ => (reg16(t, src), 15),
            };
            let (r, bout) = if left {
                let mask = (1i64 << (top + 1)) - 1;
                let s = t.b.shl(v, 1);
                let s = t.b.or(s, bin);
                let r = t.b.and(s, Val::C(mask));
                let b = t.b.shru(v, top);
                (r, t.b.and(b, Val::C(1)))
            } else {
                let s = t.b.shru(v, 1);
                let b = t.b.shl(bin, top);
                let r = t.b.or(s, b);
                (r, t.b.and(v, Val::C(1)))
            };
            t.set_flag(sel(o.f(b'o')), bout)?;
            set_reg(t, dst, r);
            Ok(())
        }
        // MOV K16 << #f, ACx (no overflow possible: acc_set); MOV K16 << #16, ACx (detected)
        "01110101 KKKKKKKK KKKKKKKK xxddffff" | "01111010 KKKKKKKK KKKKKKKK xxdd101x" => {
            let m = dm_of(t)?;
            let k = Val::C(i64::from(o.fs(b'K') as u16));
            let v = dp::w40(t, k, m.sxmd);
            if bits.starts_with("01110101") {
                let (sh, _) = dp::sfts(t, v, o.f(b'f') as i32, m.m40, m.sxmd)?;
                let p = dp::pat(t, sh);
                acc_set(t, acd, p);
                Ok(())
            } else {
                let (sh, _) = dp::sfts(t, v, 16, m.m40, m.sxmd)?;
                dp::finish(t, acd, sh, m.m40, m.satd)
            }
        }
        // ADD/SUB K16 << #f, [ACx,] ACy; … << #16
        "01110000 KKKKKKKK KKKKKKKK ssddffff"
        | "01110001 KKKKKKKK KKKKKKKK ssddffff"
        | "01111010 KKKKKKKK KKKKKKKK ssdd000x"
        | "01111010 KKKKKKKK KKKKKKKK ssdd001x" => {
            let m = dm_of(t)?;
            let n = if bits.starts_with("0111000") {
                i64::from(o.f(b'f'))
            } else {
                16
            };
            let sub = bits.starts_with("01110001") || bits.ends_with("001x");
            let a = ac(t, acs);
            let k = Val::C(i64::from(o.fs(b'K') as u16));
            let v = dp::w40(t, k, m.sxmd);
            shift_add(t, acd, a, v, Val::C(n), sub, Carry::Update, m)
        }
        // AND/OR/XOR k16 << #f, [ACx,] ACy; … << #16
        "01110010 kkkkkkkk kkkkkkkk ssddffff"
        | "01110011 kkkkkkkk kkkkkkkk ssddffff"
        | "01110100 kkkkkkkk kkkkkkkk ssddffff"
        | "01111010 kkkkkkkk kkkkkkkk ssdd010x"
        | "01111010 kkkkkkkk kkkkkkkk ssdd011x"
        | "01111010 kkkkkkkk kkkkkkkk ssdd100x" => {
            let n = if bits.starts_with("0111001") || bits.starts_with("01110100") {
                i64::from(o.f(b'f'))
            } else {
                16
            };
            let f = match bits {
                "01110010 kkkkkkkk kkkkkkkk ssddffff" | "01111010 kkkkkkkk kkkkkkkk ssdd010x" => Bit::And,
                "01110011 kkkkkkkk kkkkkkkk ssddffff" | "01111010 kkkkkkkk kkkkkkkk ssdd011x" => Bit::Or,
                _ => Bit::Xor,
            };
            let v = Val::C(i64::from(o.f(b'k')) << n);
            let a = ac(t, acs);
            let r = apply(t, f, a, v);
            acc_set(t, acd, r);
            Ok(())
        }
        // SFTSC ACx, #SHIFTW, ACy (the bit out to CARRY)
        "0001000E ddss0110 xxhhhhhh" => {
            let m = dm_of(t)?;
            let v = ac(t, acs);
            let k = o.fs(b'h');
            if (24..=31).contains(&k) {
                // a left shift past 23: its exact value by its parts
                let (x, low, out) = dp::sfts_wide(t, v, k, m.m40_c54(), m.sxmd);
                t.set_flag(Mode::Carry, out)?;
                return Ok(finish_wide_c54(t, acd, x, low, k, m)?);
            }
            let (sh, out) = dp::sfts(t, v, o.fs(b'h'), m.m40_c54(), m.sxmd)?;
            t.set_flag(Mode::Carry, out)?;
            finish_c54(t, acd, sh, m)
        }
        // SFTL ACx, #SHIFTW, ACy (logical by M40, the bit out to CARRY)
        "0001000E ddss0111 xxhhhhhh" => {
            let m = dm_of(t)?;
            let v = ac(t, acs);
            let (r, out) = dp::sftl(t, v, o.fs(b'h'), m.m40, true);
            t.set_flag(Mode::Carry, out)?;
            acc_set(t, acd, r);
            Ok(())
        }
        // SFTS dst, #-1 / #1
        "0100010E 01x0DDDD" | "0100010E 01x1DDDD" => {
            let m = dm_of(t)?;
            let n = if bits.contains("01x0") { -1 } else { 1 };
            match dst {
                Reg::Ac(d) => {
                    let v = ac(t, d);
                    let (sh, _) = dp::sfts(t, v, n, m.m40_c54(), m.sxmd)?;
                    finish_c54(t, d, sh, m)
                }
                r => {
                    let v = reg16(t, r);
                    let v = t.b.sext(v, 16);
                    let out = if n < 0 {
                        let s = t.b.shrs(v, 1);
                        t.b.zext(s, 16)
                    } else {
                        let s = t.b.shl(v, 1);
                        dp::au_sat(t, s, m.sata)
                    };
                    set16(t, r, out);
                    Ok(())
                }
            }
        }
        // SFTL dst, #1 / #-1
        "0101000E DDDDx000" | "0101000E DDDDx001" => {
            let m = dm_of(t)?;
            let left = bits.ends_with("x000");
            match dst {
                Reg::Ac(d) => {
                    let (w, mask): (i64, i64) = if m.m40 { (40, M40) } else { (32, dp::M32) };
                    let v = ac(t, d);
                    let v = t.b.and(v, Val::C(mask));
                    let (r, out) = if left {
                        let s = t.b.shl(v, 1);
                        let b = t.b.shru(v, w - 1);
                        (t.b.and(s, Val::C(mask)), t.b.and(b, Val::C(1)))
                    } else {
                        (t.b.shru(v, 1), t.b.and(v, Val::C(1)))
                    };
                    t.set_flag(Mode::Carry, out)?;
                    acc_set(t, d, r);
                    Ok(())
                }
                r => {
                    let v = reg16(t, r);
                    let (res, out) = if left {
                        let s = t.b.shl(v, 1);
                        let b = t.b.shru(v, 15);
                        (t.b.zext(s, 16), t.b.and(b, Val::C(1)))
                    } else {
                        (t.b.shru(v, 1), t.b.and(v, Val::C(1)))
                    };
                    t.set_flag(Mode::Carry, out)?;
                    set16(t, r, res);
                    Ok(())
                }
            }
        }
        // SFTL ACx, Tx, ACy (`shift::sftl_acc` by a T register: `dp::sftl`)
        "0101110E ddsstt00" => {
            let m = dm_of(t)?;
            let (n, _) = count_t(t, o, m.c54cm)?;
            let (w, mask): (i64, i64) = if m.m40 { (40, M40) } else { (32, dp::M32) };
            let a = ac(t, acs);
            let v = t.b.and(a, Val::C(mask));
            // left (0 to 31): the bit out at w - n (none for n = 0: the masked value has no bit w)
            let l = t.b.bin(ngfxe_xlat::ir::Bin::Shl, v, n);
            let l = t.b.and(l, Val::C(mask));
            let wn = t.b.sub(Val::C(w), n);
            let lo = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, v, wn);
            let lo = t.b.and(lo, Val::C(1));
            // right (1 to 32)
            let k = t.b.sub(Val::C(0), n);
            let r = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, v, k);
            let k1 = t.b.sub(k, Val::C(1));
            let ro = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, v, k1);
            let ro = t.b.and(ro, Val::C(1));
            let neg = t.b.lts(n, Val::C(0));
            let res = t.b.select(neg, r, l);
            let out = t.b.select(neg, ro, lo);
            t.set_flag(Mode::Carry, out)?;
            acc_set(t, acd, res);
            Ok(())
        }
        // SFTCC ACx, TCx (`shift::sftcc`)
        "0101101E ddxxxx1q" => {
            let v = ac(t, acd);
            let b31 = t.b.shru(v, 31);
            let b31 = t.b.and(b31, Val::C(1));
            let b30 = t.b.shru(v, 30);
            let b30 = t.b.and(b30, Val::C(1));
            let z = t.b.eqz(v);
            let d = t.b.ne(b31, b30);
            let stop = t.b.or(z, d);
            let sh = t.b.shl(v, 1);
            let n = t.b.select(stop, v, sh);
            acc_set(t, acd, n);
            t.set_flag(tc(o.f(b'q')), stop)
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
