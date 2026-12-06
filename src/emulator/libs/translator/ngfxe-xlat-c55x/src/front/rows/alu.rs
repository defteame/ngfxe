// SPDX-License-Identifier: MPL-2.0

//! **The D unit's ALU** (`ngfxe_cpu_c55x::unit::d::alu` registers its rows): add and subtract, the logic operations,
//! the compares (`CMP`, `CMPAND`/`CMPOR`), `NEG`, `ABS`, `MAX`/`MIN`, `NOT`, and a memory word's operations with a
//! constant (`AND`/`OR`/`XOR k16, Smem`, `ADD K16, Smem`).

use super::*;

/// `d40`: an operand as a D-unit arithmetic input (40 bits; a word extended by SXMD).
fn d40(t: &mut Tx, a: Opd, sxmd: bool) -> Val {
    match a {
        Opd::Reg(Reg::Ac(n)) => ac(t, n),
        Opd::Reg(r) => {
            let w = reg16(t, r);
            dp::w40(t, w, sxmd)
        }
        Opd::Word(w) => dp::w40(t, w, sxmd),
        Opd::Uns(w) => t.b.zext(w, 16),
    }
}

/// `z40`: an operand as a D-unit bitwise input (a word zero-extended).
fn z40(t: &mut Tx, a: Opd) -> Val {
    match a {
        Opd::Reg(Reg::Ac(n)) => ac(t, n),
        Opd::Reg(r) => reg16(t, r),
        Opd::Word(w) | Opd::Uns(w) => t.b.zext(w, 16),
    }
}

/// `a16`: an operand as an A-unit input (16 bits).
fn a16(t: &mut Tx, a: Opd) -> Val {
    match a {
        Opd::Reg(r) => reg16(t, r),
        Opd::Word(w) | Opd::Uns(w) => t.b.zext(w, 16),
    }
}

/// `arith`: `dst = a ± b`, in the unit the destination names.
fn arith(t: &mut Tx, d: Reg, a: Opd, b: Opd, sub: bool) -> Translated<()> {
    let m = dm_of(t)?;
    match d {
        Reg::Ac(n) => {
            let (pa, pb) = (d40(t, a, m.sxmd), d40(t, b, m.sxmd));
            if sub {
                dp::sub(t, n, pa, pb, Val::C(0), m, Carry::Update)
            } else {
                dp::add(t, n, pa, pb, Val::C(0), m, Carry::Update)
            }
        }
        _ => {
            let (va, vb) = (a16(t, a), a16(t, b));
            let (va, vb) = (t.b.sext(va, 16), t.b.sext(vb, 16));
            let v = if sub { t.b.sub(va, vb) } else { t.b.add(va, vb) };
            let r = dp::au_sat(t, v, m.sata);
            set16(t, d, r);
            Ok(())
        }
    }
}

/// `logic`: `dst = a op b`, 40 bits zero-extended in the D unit, 16 in the A unit.
fn logic(t: &mut Tx, d: Reg, a: Opd, b: Opd, f: Bit) {
    match d {
        Reg::Ac(n) => {
            let (x, y) = (z40(t, a), z40(t, b));
            let v = apply(t, f, x, y);
            acc_set(t, n, v);
        }
        _ => {
            let (x, y) = (a16(t, a), a16(t, b));
            let v = apply(t, f, x, y);
            set16(t, d, v);
        }
    }
}

/// The D unit's ALU rows, an arm each; [`Unmade::Elsewhere`] for a row of another unit's.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, src, dst, .. } = d;
    let made: Translated<()> = match bits {
        "0010010E SSSSDDDD" => arith(t, dst, Opd::Reg(dst), Opd::Reg(src), false),
        "0010011E SSSSDDDD" => arith(t, dst, Opd::Reg(dst), Opd::Reg(src), true),
        "0100000E kkkkDDDD" => arith(t, dst, Opd::Reg(dst), Opd::Uns(Val::C(i64::from(o.f(b'k')))), false),
        "0100001E kkkkDDDD" => arith(t, dst, Opd::Reg(dst), Opd::Uns(Val::C(i64::from(o.f(b'k')))), true),
        "01111011 KKKKKKKK KKKKKKKK DDDDSSSS" | "01111100 KKKKKKKK KKKKKKKK DDDDSSSS" => {
            let k = Val::C(i64::from(o.fs(b'K') as u16));
            arith(t, dst, Opd::Reg(src), Opd::Word(k), bits.starts_with("01111100"))
        }
        "11010110 MMMMMMMM DDDDSSSS" | "11010111 MMMMMMMM DDDDSSSS" => {
            let w = word(t, o)?;
            arith(t, dst, Opd::Reg(src), Opd::Word(w), bits.starts_with("11010111"))
        }
        "11011000 MMMMMMMM DDDDSSSS" => {
            let w = word(t, o)?;
            arith(t, dst, Opd::Word(w), Opd::Reg(src), true)
        }
        "0010100E SSSSDDDD" => {
            logic(t, dst, Opd::Reg(dst), Opd::Reg(src), Bit::And);
            Ok(())
        }
        "0010101E SSSSDDDD" => {
            logic(t, dst, Opd::Reg(dst), Opd::Reg(src), Bit::Or);
            Ok(())
        }
        "0010110E SSSSDDDD" => {
            logic(t, dst, Opd::Reg(dst), Opd::Reg(src), Bit::Xor);
            Ok(())
        }
        "0001100E kkkkkkkk DDDDSSSS"
        | "0001101E kkkkkkkk DDDDSSSS"
        | "0001110E kkkkkkkk DDDDSSSS"
        | "01111101 kkkkkkkk kkkkkkkk DDDDSSSS"
        | "01111110 kkkkkkkk kkkkkkkk DDDDSSSS"
        | "01111111 kkkkkkkk kkkkkkkk DDDDSSSS" => {
            let f = match &bits[..8] {
                "0001100E" | "01111101" => Bit::And,
                "0001101E" | "01111110" => Bit::Or,
                _ => Bit::Xor,
            };
            let k = Val::C(i64::from(o.f(b'k') as u16));
            logic(t, dst, Opd::Reg(src), Opd::Uns(k), f);
            Ok(())
        }
        "11011001 MMMMMMMM DDDDSSSS" | "11011010 MMMMMMMM DDDDSSSS" | "11011011 MMMMMMMM DDDDSSSS" => {
            let f = match &bits[..8] {
                "11011001" => Bit::And,
                "11011010" => Bit::Or,
                _ => Bit::Xor,
            };
            let w = word(t, o)?;
            logic(t, dst, Opd::Reg(src), Opd::Uns(w), f);
            Ok(())
        }
        // CMP src RELOP dst, TCx
        // CMP[U] src RELOP dst, TCx; CMPAND/CMPOR[U] src RELOP dst, [!]TCy, TCx (`alu::cmp`)
        "0001001E SSSSRR00 DDDDxuxq"
        | "0001001E SSSSRR01 DDDD0upq"
        | "0001001E SSSSRR01 DDDD1upq"
        | "0001001E SSSSRR10 DDDD0upq"
        | "0001001E SSSSRR10 DDDD1upq" => {
            let m = dm_of(t)?;
            let uns = o.f(b'u') == 1;
            let (a, b) = match (src, dst) {
                (Reg::Ac(i), Reg::Ac(j)) => {
                    let (p, q) = (ac(t, i), ac(t, j));
                    match (m.m40_c54(), uns) {
                        (true, false) => (t.b.sext(p, 40), t.b.sext(q, 40)),
                        (true, true) => (t.b.and(p, Val::C(M40)), t.b.and(q, Val::C(M40))),
                        (false, false) => (t.b.sext(p, 32), t.b.sext(q, 32)),
                        (false, true) => (t.b.zext(p, 32), t.b.zext(q, 32)),
                    }
                }
                _ => {
                    let (p, q) = (reg16(t, src), reg16(t, dst));
                    if uns {
                        (t.b.zext(p, 16), t.b.zext(q, 16))
                    } else {
                        (t.b.sext(p, 16), t.b.sext(q, 16))
                    }
                }
            };
            let r = match o.f(b'R') & 3 {
                0 => t.b.eq(a, b),
                1 => t.b.lts(a, b),
                2 => t.b.ge_s(a, b),
                _ => t.b.ne(a, b),
            };
            let r = if bits.ends_with("xuxq") {
                r
            } else {
                // the other flag, complemented with `!`, and'ed or or'ed
                let p = if o.f(b'p') & 1 == 0 { Mode::Tc1 } else { Mode::Tc2 };
                let y = t.flag(p);
                let y = if bits.contains("DDDD1") { t.b.eqz(y) } else { y };
                if bits.contains("RR01") {
                    t.b.and(r, y)
                } else {
                    t.b.or(r, y)
                }
            };
            let tc = if o.f(b'q') & 1 == 0 { Mode::Tc1 } else { Mode::Tc2 };
            t.set_flag(tc, r)
        }
        // CMP Smem == K16, TCx
        "11110000 MMMMMMMM KKKKKKKK KKKKKKKK" | "11110001 MMMMMMMM KKKKKKKK KKKKKKKK" => {
            let w = word(t, o)?;
            let r = t.b.eq(w, Val::C(i64::from(o.fs(b'K') as u16)));
            let tc = if bits.starts_with("11110000") {
                Mode::Tc1
            } else {
                Mode::Tc2
            };
            t.set_flag(tc, r)
        }
        // NEG src, dst
        "0011010E SSSSDDDD" => {
            let m = dm_of(t)?;
            match dst {
                Reg::Ac(n) => {
                    let sv = d40(t, Opd::Reg(src), m.sxmd);
                    dp::sub(t, n, Val::C(0), sv, Val::C(0), m, Carry::Update)
                }
                d => {
                    let v = reg16(t, src);
                    let v = t.b.sext(v, 16);
                    let v = t.b.sub(Val::C(0), v);
                    let r = dp::au_sat(t, v, m.sata);
                    set16(t, d, r);
                    Ok(())
                }
            }
        }
        // ABS src, dst
        "0011001E SSSSDDDD" => {
            let m = dm_of(t)?;
            match dst {
                Reg::Ac(n) => {
                    let sv = d40(t, Opd::Reg(src), m.sxmd);
                    let sign = if m.m40_c54() {
                        t.b.shru(sv, 39)
                    } else {
                        t.b.shru(sv, 31)
                    };
                    let sign = t.b.and(sign, Val::C(1));
                    let v = dp::val(t, sv);
                    let nv = t.b.sub(Val::C(0), v);
                    let v = t.b.select(sign, nv, v);
                    let (p, _) = dp::checked(t, n, v, m.m40, m.satd)?;
                    acc_set(t, n, p);
                    let z = t.b.eqz(p);
                    t.set_flag(Mode::Carry, z)
                }
                d => {
                    let v = reg16(t, src);
                    let v = t.b.sext(v, 16);
                    let neg = t.b.lts(v, Val::C(0));
                    let nv = t.b.sub(Val::C(0), v);
                    let a = t.b.select(neg, nv, v);
                    let r = dp::au_sat(t, a, m.sata);
                    set16(t, d, r);
                    Ok(())
                }
            }
        }
        // AND/OR/XOR k16, Smem (a read-modify-write of the word)
        "11110100 MMMMMMMM kkkkkkkk kkkkkkkk"
        | "11110101 MMMMMMMM kkkkkkkk kkkkkkkk"
        | "11110110 MMMMMMMM kkkkkkkk kkkkkkkk" => {
            let a = ea::smem(t, o, Size::Word)?;
            let w = t.read(a);
            let f = match &bits[..8] {
                "11110100" => Bit::And,
                "11110101" => Bit::Or,
                _ => Bit::Xor,
            };
            let v = apply(t, f, w, Val::C(i64::from(o.f(b'k') as u16)));
            t.write(a, v)
        }
        // MAX / MIN [src,] dst
        "0010111E SSSSDDDD" | "0011000E SSSSDDDD" => {
            let max = bits.starts_with("0010111E");
            let m = dm_of(t)?;
            match dst {
                Reg::Ac(n) => {
                    if m.c54cm {
                        return Err(no("C54CM's MAX/MIN").into());
                    }
                    let sv = d40(t, Opd::Reg(src), m.sxmd);
                    let other = ac(t, n);
                    let (a, b) = if m.m40 {
                        (dp::val(t, sv), dp::val(t, other))
                    } else {
                        (t.b.sext(sv, 32), t.b.sext(other, 32))
                    };
                    let take = if max { t.b.gts(a, b) } else { t.b.lts(a, b) };
                    let nt = t.b.not1(take);
                    t.set_flag(Mode::Carry, nt)?;
                    let r = t.b.select(take, sv, other);
                    acc_set(t, n, r);
                    Ok(())
                }
                d => {
                    let (a, b) = (reg16(t, src), reg16(t, d));
                    let (sa, sb) = (t.b.sext(a, 16), t.b.sext(b, 16));
                    let take = if max { t.b.gts(sa, sb) } else { t.b.lts(sa, sb) };
                    let r = t.b.select(take, a, b);
                    set16(t, d, r);
                    Ok(())
                }
            }
        }
        // NOT [src,] dst
        "0011011E SSSSDDDD" => {
            match dst {
                Reg::Ac(n) => {
                    let v = z40(t, Opd::Reg(src));
                    let r = t.b.xor(v, Val::C(-1));
                    acc_set(t, n, r);
                }
                d => {
                    let v = reg16(t, src);
                    let r = t.b.xor(v, Val::C(0xFFFF));
                    set16(t, d, r);
                }
            }
            Ok(())
        }
        // ADD K16, Smem (both shifted to bits 31-16, overflow at 31 into ACOV0, SATD saturates the word)
        "11110111 MMMMMMMM KKKKKKKK KKKKKKKK" => {
            let a = ea::smem(t, o, Size::Word)?;
            let w = t.read(a);
            let m = dm_of(t)?;
            let x = dp::sx16(t, w, m.sxmd);
            let k = dp::sx16(t, Val::C(i64::from(o.fs(b'K') as u16)), m.sxmd);
            let (x, k) = (t.b.shl(x, 16), t.b.shl(k, 16));
            let (px, pk) = (t.b.and(x, Val::C(M40)), t.b.and(k, Val::C(M40)));
            let c = dp::carry_add(t, px, pk, Val::C(0), false);
            t.set_flag(Mode::Carry, c)?;
            let v = t.b.add(x, k);
            let f = dp::fits(t, v, false);
            let ovf = t.b.not1(f);
            dp::flag_overflow(t, 0, ovf)?;
            let hi = t.b.shrs(v, 16);
            let hi = t.b.zext(hi, 16);
            let outw = if m.satd {
                let neg = t.b.lts(v, Val::C(0));
                let s = t.b.select(neg, Val::C(0x8000), Val::C(0x7FFF));
                t.b.select(ovf, s, hi)
            } else {
                hi
            };
            t.write(a, outw)
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
