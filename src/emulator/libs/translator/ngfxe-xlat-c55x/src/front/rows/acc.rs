// SPDX-License-Identifier: MPL-2.0

//! **The accumulators' loads and stores** (`ngfxe_cpu_c55x::unit::d::acc` registers them): `MOV` between an
//! accumulator and memory or a register (whole, its high half, `dbl`, `dual`, `pair`, shifted, rounded, saturated) and
//! the rows that store as they add (`acc::op_store`).

use super::*;

/// Writes the long word `hi:lo` at the row's `Lmem` operand.
fn write_lmem<B: C55xBus>(t: &mut Tx, o: &Op<B>, hi: Val, lo: Val) -> Translated<()> {
    let a = ea::smem(t, o, Size::Long)?;
    t.write(a, hi)?;
    let a1 = t.b.xor(a, Val::C(1));
    t.write(a1, lo)
}

/// `acc::store_word`: the word the shifter gives a store of `acc` (shifted by the constant `n`, rounded, saturated).
#[allow(clippy::too_many_arguments)]
fn store_word(t: &mut Tx, acc: Val, n: Val, rnd: bool, sat: bool, uns: bool, hi: bool, m: Dm) -> Translated<Val> {
    if m.c54cm {
        return Err(no("C54CM's stores"));
    }
    let signed = !uns && m.sxmd;
    let v = if signed {
        dp::val(t, acc)
    } else {
        t.b.and(acc, Val::C(M40))
    };
    let v = match n {
        Val::C(0) => v,
        Val::C(k) if k > 0 => {
            if k > 23 {
                return Err(no("a store shifted left by more than 23"));
            }
            t.b.shl(v, k)
        }
        Val::C(k) => t.b.shrs(v, (-k).min(63)),
        Val::V(_) => {
            // a count past 23 by its exact value's parts
            let l = dp::shl_wide(t, v, n);
            let neg = t.b.sub(Val::C(0), n);
            let big = t.b.gts(neg, Val::C(63));
            let k = t.b.select(big, Val::C(63), neg);
            let r = t.b.bin(ngfxe_xlat::ir::Bin::ShrS, v, k);
            let isneg = t.b.lts(n, Val::C(0));
            t.b.select(isneg, r, l)
        }
    };
    // a high word's store keeps bits 16 and up alone (`round_hi`)
    let v = match (rnd, hi) {
        (true, true) => dp::round_hi(t, v, m.rdm),
        (true, false) => dp::round_add(t, v, m.rdm),
        (false, _) => v,
    };
    let v = if sat {
        let ovf = if uns {
            let a = t.b.ge_s(v, Val::C(0));
            let b = t.b.lts(v, Val::C(1 << 32));
            let f = t.b.and(a, b);
            t.b.not1(f)
        } else {
            let f = dp::fits(t, v, false);
            t.b.not1(f)
        };
        let s = if uns {
            Val::C(0xFFFF_FFFF)
        } else {
            let neg = t.b.lts(v, Val::C(0));
            t.b.select(neg, Val::C(-0x8000_0000), Val::C(0x7FFF_FFFF))
        };
        t.b.select(ovf, s, v)
    } else {
        v
    };
    let w = if hi { t.b.shrs(v, 16) } else { v };
    Ok(t.b.zext(w, 16))
}

/// The accumulators' loads and stores, an arm each; [`Unmade::Elsewhere`] for a row of another unit's.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded {
        bits, acs, acd, dst, ..
    } = d;
    let made: Translated<()> = match bits {
        // MOV ACx, dbl(Lmem)
        "11101011 MMMMMMMM xxss10x0" => {
            let v = ac(t, acs);
            let hi = t.b.shru(v, 16);
            let hi = t.b.zext(hi, 16);
            let lo = t.b.zext(v, 16);
            write_lmem(t, o, hi, lo)
        }
        // MOV ACx >> #1, dual(Lmem)
        "11101011 MMMMMMMM xxss1101" /* not-a-model-name: an opcode bit pattern */ => {
            let m = dm_of(t)?;
            if m.c54cm && m.sst {
                return Err(no("SST under C54CM").into());
            }
            let v = ac(t, acs);
            let half = |t: &mut Tx, w: Val| {
                if m.sxmd {
                    let s = t.b.sext(w, 16);
                    let s = t.b.shrs(s, 1);
                    t.b.zext(s, 16)
                } else {
                    let z = t.b.zext(w, 16);
                    t.b.shru(z, 1)
                }
            };
            let h = t.b.shru(v, 16);
            let h = half(t, h);
            let l = half(t, v);
            write_lmem(t, o, h, l)
        }
        // MOV HI(ACx), Smem
        "101111ss MMMMMMMM" => {
            let v = ac(t, acs);
            let v = t.b.shru(v, 16);
            let v = t.b.zext(v, 16);
            let a = ea::smem(t, o, Size::Word)?;
            t.write(a, v)
        }
        // MOV Smem << #16, ACx
        "101100dd MMMMMMMM" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            load_hi(t, acd, w, m)
        }
        // MOV [uns(]Smem[)], ACx
        "11011111 MMMMMMMM xxdd010u" => {
            let w = word(t, o)?;
            let v = if o.f(b'u') == 1 { w } else { extend16(t, w)? };
            acc_set(t, acd, v);
            Ok(())
        }
        // MOV[40] dbl(Lmem), ACx
        "11101101 MMMMMMMM xxdd100g" => {
            let (hi, lo) = lword(t, o)?;
            let m40 = t.mode(Mode::M40)? || o.f(b'g') == 1;
            let sxmd = t.mode(Mode::Sxmd)?;
            let h = t.b.shl(hi, 16);
            let v = t.b.or(h, lo);
            let v = dp::sx32(t, v, sxmd);
            let v = t.b.and(v, Val::C(M40));
            dp::acc_move(t, acd, v, m40)
        }
        // MOV Xmem, Ymem, ACx
        "10000001 mmmmmmnn nnnn10dd" => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let (xv, yv) = (t.read(ax), t.read(ay));
            let m = dm_of(t)?;
            let hi = dp::sx16(t, yv, m.sxmd);
            let lo_ok = t.b.ge_s(hi, Val::C(-0x8000));
            let hi_ok = t.b.lts(hi, Val::C(0x8000));
            let fits = t.b.and(lo_ok, hi_ok);
            let ovf = t.b.not1(fits);
            dp::flag_overflow(t, acd, ovf)?;
            let hi = if m.satd && !m.c54cm {
                t.b.select(ovf, Val::C(0x7FFF), hi)
            } else {
                hi
            };
            let h = t.b.shl(hi, 16);
            let h = t.b.and(h, Val::C(M40));
            let r = t.b.or(h, xv);
            acc_set(t, acd, r);
            Ok(())
        }
        // MOV HI(ACx), TAx
        "0100010E 00ssDDDD" => {
            if dst.is_acc() {
                return Err(no("MOV HI(ACx), ACy").into());
            }
            let v = ac(t, acs);
            let v = t.b.shru(v, 16);
            let v = t.b.zext(v, 16);
            set16(t, dst, v);
            Ok(())
        }
        // stores through the shifter: MOV [rnd(]HI(ACx)[)] / saturate, ACx << Tx, … to Smem
        "11101000 MMMMMMMM ssxxx0xr"
        | "11101000 MMMMMMMM ssxxx1ur"
        | "11100111 MMMMMMMM sstt00xx"
        | "11100111 MMMMMMMM sstt10xr"
        | "11100111 MMMMMMMM sstt11ur"
        | "11101001 MMMMMMMM sshhhhhh"
        | "11101010 MMMMMMMM sshhhhhh"
        | "11111010 MMMMMMMM xxhhhhhh ssxxx0xr"
        | "11111010 MMMMMMMM uxhhhhhh ssxxx1xr" => {
            let m = dm_of(t)?;
            let (shift_t, shift_w) = (bits.starts_with("11100111"), bits.contains("hhhhhh"));
            let (lo_kind, hisat) = match bits {
                "11100111 MMMMMMMM sstt00xx" | "11101001 MMMMMMMM sshhhhhh" => (true, false),
                "11101000 MMMMMMMM ssxxx1ur" | "11100111 MMMMMMMM sstt11ur" | "11111010 MMMMMMMM uxhhhhhh ssxxx1xr" => {
                    (false, true)
                }
                _ => (false, false),
            };
            let n = if shift_t {
                count_t(t, o, m.c54cm)?.0
            } else if shift_w {
                Val::C(i64::from(o.fs(b'h')))
            } else {
                Val::C(0)
            };
            let acc = ac(t, acs);
            let rnd = !lo_kind && o.f(b'r') == 1;
            let w = store_word(t, acc, n, rnd, hisat, hisat && o.f(b'u') == 1, !lo_kind, m)?;
            let a = ea::smem(t, o, Size::Word)?;
            t.write(a, w)
        }
        // ADD/SUB Xmem << #16, ACx, ACy :: MOV HI(ACy << T2), Ymem (`acc::op_store`)
        "10000111 mmmmmmnn nnnnssdd 100xxxxx" | "10000111 mmmmmmnn nnnnssdd 101xxxxx" => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let xv = t.read(ax);
            let m = dm_of(t)?;
            if m.c54cm {
                return Err(no("C54CM").into());
            }
            let stored = ac(t, acd);
            let w = hi_shift_t2(t, stored, m)?;
            let a = ac(t, acs);
            let v = dp::w40(t, xv, m.sxmd);
            if bits.ends_with("100xxxxx") {
                shift_add(t, acd, a, v, Val::C(16), false, Carry::Update, m)?;
            } else {
                let (sh, _) = dp::sfts(t, v, 16, m.m40_c54(), m.sxmd)?;
                let b = dp::stage(t, acd, sh, m.m40, m.satd, !m.c54cm)?;
                dp::sub(t, acd, b, a, Val::C(0), m, Carry::Update)?;
            }
            t.write(ay, w)
        }
        // MOV Xmem << #16, ACy :: MOV HI(ACx << T2), Ymem (`acc::op_store`, the load)
        "10000111 mmmmmmnn nnnnssdd 110xxxxx" => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let xv = t.read(ax);
            let m = dm_of(t)?;
            if m.c54cm {
                return Err(no("C54CM").into());
            }
            let acc = ac(t, acs);
            let w = hi_shift_t2(t, acc, m)?;
            load_hi(t, acd, xv, m)?;
            t.write(ay, w)
        }
        // MOV [uns(]Smem[)] << #SHIFTW, ACx (`load_shifted`, no rounding)
        "11111001 MMMMMMMM uxhhhhhh xxdd10xx" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            if m.c54cm {
                return Err(no("C54CM").into());
            }
            let v = if o.f(b'u') == 1 {
                t.b.zext(w, 16)
            } else {
                dp::w40(t, w, m.sxmd)
            };
            let k = o.fs(b'h');
            if t.rev2() && (24..=31).contains(&k) {
                // a left shift past 23: its exact value by its parts
                let (x, low, _) = dp::sfts_wide(t, v, k, m.m40_c54(), m.sxmd);
                return Ok(dp::finish_wide(t, acd, x, low, k, m.m40, m.satd)?);
            }
            let (sh, _) = dp::sfts(t, v, k, m.m40_c54(), m.sxmd)?;
            dp::finish(t, acd, sh, m.m40, m.satd)
        }
        // MOV TAx, HI(ACx) (`acc::mov_ta_hi`): the register << 16, bits 15-0 cleared, the overflow and SATD
        "0101001E SSSS00dd" => {
            let s = Reg::of(o.f(b'S'));
            if matches!(s, Reg::Ac(_)) {
                return Err(no("an accumulator where the row takes TAx (the interpreter stops)").into());
            }
            let m = dm_of(t)?;
            let w = reg16(t, s);
            let x = dp::sx16(t, w, m.sxmd);
            let v = t.b.shl(x, 16);
            dp::finish(t, acd, v, m.m40, m.satd)
        }
        // MOV [uns(]saturate(ACx)[)], dbl(Lmem) (`acc::mov_sat_dbl`)
        "11101011 MMMMMMMM xxss10u1" => {
            let m = dm_of(t)?;
            if m.c54cm && m.sst {
                return Err(no("SST under C54CM (the interpreter stops)").into());
            }
            let acc = ac(t, acs);
            let uns = o.f(b'u') == 1;
            let hi = store_word(t, acc, Val::C(0), false, true, uns, true, m)?;
            let lo = store_word(t, acc, Val::C(0), false, true, uns, false, m)?;
            write_lmem(t, o, hi, lo)
        }
        // MOV pair(HI(ACx)), dbl(Lmem); MOV pair(LO(ACx)), dbl(Lmem) (`acc::mov_pair_store`)
        "11101011 MMMMMMMM xxss1110" | "11101011 MMMMMMMM xxss1111" => { // not-a-model-name: an opcode bit pattern
            let n = match o.f(b's') {
                0 => 0,
                2 => 2,
                _ => return Err(no("pair() of AC1 or AC3 (the interpreter stops)").into()),
            };
            let hi = bits.ends_with("1110"); // not-a-model-name: an opcode bit pattern
            let half = |t: &mut Tx, v: Val| {
                let h = if hi { t.b.shru(v, 16) } else { v };
                t.b.zext(h, 16)
            };
            let (a, b) = (ac(t, n), ac(t, n + 1));
            let (x, y) = (half(t, a), half(t, b));
            write_lmem(t, o, x, y)
        }
        // MOV dbl(Lmem), pair(HI(ACx)); MOV dbl(Lmem), pair(LO(ACx)) (`acc::mov_pair_load`)
        "11101101 MMMMMMMM xxdd101x" | "11101101 MMMMMMMM xxdd110x" => {
            let n = match o.f(b'd') {
                0 => 0,
                2 => 2,
                _ => return Err(no("pair() of AC1 or AC3 (the interpreter stops)").into()),
            };
            let hi = bits.ends_with("101x");
            let a = ea::smem(t, o, Size::Long)?;
            let h = t.read(a);
            let a1 = t.b.xor(a, Val::C(1));
            let l = t.read(a1);
            let m = dm_of(t)?;
            for (k, w) in [(n, h), (n + 1, l)] {
                if hi && m.c54cm {
                    load_hi(t, k, w, m)?;
                } else if hi {
                    let s = dp::sx16(t, w, m.sxmd);
                    let s = t.b.shl(s, 16);
                    acc_set(t, k, s);
                } else {
                    let s = dp::sx16(t, w, m.sxmd);
                    acc_set(t, k, s);
                }
            }
            Ok(())
        }
        // MOV [rnd(]Smem << Tx[)], ACx (`acc::mov_smem_tx`, `load_shifted`)
        "11011101 MMMMMMMM xrddtt11" => {
            let w = word(t, o)?;
            let m = dm_of(t)?;
            if m.c54cm {
                return Err(no("C54CM").into());
            }
            let v = dp::w40(t, w, m.sxmd);
            let (n, sat) = count_t(t, o, m.c54cm)?;
            let (sh, _) = dp::sfts_dyn(t, v, n, m.m40_c54(), m.sxmd)?;
            dp::flag_overflow(t, acd, sat)?;
            let rnd = o.f(b'r') == 1;
            dp::finish_r(t, acd, sh, m.m40, m.satd, rnd.then_some(m.rdm), true)
        }
        // MOV ACx, Xmem, Ymem (`acc::mov_acc_xy`)
        "10000000 mmmmmmnn nnnn10ss" => {
            let acc = ac(t, acs);
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let lo = t.b.zext(acc, 16);
            let hi = t.b.shru(acc, 16);
            let hi = t.b.zext(hi, 16);
            t.write(ax, lo)?;
            t.write(ay, hi)
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
