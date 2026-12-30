// SPDX-License-Identifier: MPL-2.0

//! **The D unit's MACs** (`ngfxe_cpu_c55x::unit::d::mac` registers their rows): `MPY`, `MAC`, `MAS` and the squares
//! on registers, memory, constants and `Cmem`, the dual MACs, the rows that store or load beside a MAC, `ADDV`,
//! `LMS`, `SQDST`, `ABDST`, `FIRSADD`/`FIRSSUB`.

use super::*;
use crate::front::sums::{Product, Sum};

/// What a MAC's product is accumulated with (`mac::Acc`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Acc {
    None,
    Add,
    Sub,
    AddShr,
}

/// `mac::out`: `ACn = acc ∘ p`, rounded with `rnd`, by M40 and SATD.
fn out(t: &mut Tx, n: u8, how: Acc, acc: Val, p: Val, m: Dm, rnd: bool) -> Translated<()> {
    let v = match how {
        Acc::None => p,
        Acc::Add => {
            let a = dp::val(t, acc);
            t.b.add(a, p)
        }
        Acc::Sub => {
            let a = dp::val(t, acc);
            t.b.sub(a, p)
        }
        Acc::AddShr => {
            let a = dp::val(t, acc);
            let a = t.b.shrs(a, 16);
            t.b.add(a, p)
        }
    };
    dp::finish_r(t, n, v, m.m40, m.satd, rnd.then_some(m.rdm), true)
}

/// `mac::in17x`: a dual-memory multiplier input, zero-extended with `uns`, else sign-extended; under SXMD = 0 a value
/// with bit 15 set stops (a guard).
fn in17x(t: &mut Tx, v: Val, uns: bool, sxmd: bool) -> Translated<Val> {
    if uns {
        return Ok(t.b.zext(v, 16));
    }
    if !sxmd {
        let b15 = t.b.and(v, Val::C(0x8000));
        let ok = t.b.eqz(b15);
        t.guard(ok)?;
    }
    Ok(t.b.sext(v, 16))
}

/// The dual MAC rows' two operations (`mac::register`'s table): the first (`None` for `AMAR Xmem`), the second.
fn dual_mac_kind(bits: &str) -> Option<(Option<Acc>, Acc)> {
    use Acc::{Add, AddShr, Sub};
    Some(match bits {
        "10000010 mmmmmmnn nnnn00cc uwddbbgr" => (Some(Acc::None), Acc::None),
        "10000010 mmmmmmnn nnnn01cc uwddbbgr" => (Some(Add), Acc::None),
        "10000010 mmmmmmnn nnnn10cc uwddbbgr" => (Some(Sub), Acc::None),
        "10000010 mmmmmmnn nnnn11cc uwxxddgr" => (None, Acc::None),
        "10000011 mmmmmmnn nnnn00cc uwddbbgr" => (Some(Add), Add),
        "10000011 mmmmmmnn nnnn01cc uwddbbgr" => (Some(Sub), Add),
        "10000011 mmmmmmnn nnnn10cc uwddbbgr" => (Some(AddShr), Add),
        "10000011 mmmmmmnn nnnn11cc uwxxddgr" => (None, Add),
        "10000100 mmmmmmnn nnnn00cc uwddbbgr" => (Some(Sub), AddShr),
        "10000100 mmmmmmnn nnnn01cc uwxxddgr" => (None, AddShr),
        "10000100 mmmmmmnn nnnn10cc uwddbbgr" => (Some(Acc::None), AddShr),
        "10000100 mmmmmmnn nnnn11cc uwddbbgr" => (Some(AddShr), AddShr),
        "10000101 mmmmmmnn nnnn00cc uwxxddgr" => (None, Sub),
        "10000101 mmmmmmnn nnnn01cc uwddbbgr" => (Some(Sub), Sub),
        _ => return None,
    })
}

/// **A multiply-and-add whose repeats are a sum** ([`crate::front::sums`]): products of words at pointers that walk,
/// each added to the accumulator it is kept in or taken from it, nothing rounded on the way.
///
/// # Errors
/// Any other row or form.
pub(in crate::front) fn sum_of<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<Sum> {
    let not = no("no sum of products");
    let minus = |how: Acc| match how {
        Acc::Add => Ok(false),
        Acc::Sub => Ok(true),
        Acc::None | Acc::AddShr => Err(not),
    };
    if o.f(b'r') == 1 {
        return Err(not);
    }
    let bits = o.row().bits;
    let (acs, acd) = (o.f(b's') as u8 & 3, o.f(b'd') as u8 & 3);
    let (m, g) = (dm_of(t)?, o.f(b'g') == 1);
    let (u, w) = (o.f(b'u') == 1, o.f(b'w') == 1);
    // `in17x`: under SXMD = 0 a signed input may stop
    let open = |uns: &[bool]| !m.sxmd && uns.contains(&false);
    let product = |acc: u8, minus: bool, of: [(usize, bool); 2]| Product { acc, minus, of };
    if let Some((first, second)) = dual_mac_kind(bits) {
        if open(&[u, w]) {
            return Err(not);
        }
        let [x, y] = ea::dual_walks(t, o)?;
        let c = ea::cmem_walk(t, o)?;
        let products = match first {
            Some(first) => {
                let b = o.f(b'b') as u8 & 3;
                dp::two_results(acd, b)?;
                vec![
                    product(acd, minus(first)?, [(0, u), (2, w)]),
                    product(b, minus(second)?, [(1, u), (2, w)]),
                ]
            }
            None => vec![product(acd, minus(second)?, [(1, u), (2, w)])],
        };
        return Sum::of(vec![(x, first.is_some()), (y, true), (c, true)], products, m.m40_if(g));
    }
    let with_t3 = |s: Sum| Sum {
        t3: o.f(b'U') == 1,
        ..s
    };
    match bits {
        "10000110 mmmmmmnn nnnnssdd 001guwUr" | "10000110 mmmmmmnn nnnnssdd 011guwUr" => {
            if acs != acd || open(&[u, w]) {
                return Err(not);
            }
            let [x, y] = ea::dual_walks(t, o)?;
            let products = vec![product(acd, bits.ends_with("011guwUr"), [(0, u), (1, w)])];
            Sum::of(vec![(x, true), (y, true)], products, m.m40_if(g)).map(with_t3)
        }
        "11010001 MMMMMMMM Urdd01cc" | "11010001 MMMMMMMM Urdd10cc" => {
            let (s, c) = (ea::smem_walk(t, o)?, ea::cmem_walk(t, o)?);
            let products = vec![product(acd, bits.ends_with("10cc"), [(0, false), (1, false)])];
            Sum::of(vec![(s, true), (c, true)], products, m).map(with_t3)
        }
        "11010010 MMMMMMMM Urdd10ss" | "11010010 MMMMMMMM Urdd11ss" if acs == acd => {
            let s = ea::smem_walk(t, o)?;
            let products = vec![product(acd, bits.ends_with("11ss"), [(0, false); 2])];
            Sum::of(vec![(s, true)], products, m).map(with_t3)
        }
        _ => Err(not),
    }
}

/// `mac::t3`: T3 takes `v` where the row's `U` bit asks (`[T3 = ]`).
fn t3<B: C55xBus>(t: &mut Tx, o: &Op<B>, v: Val) {
    if o.f(b'U') == 1 {
        set_t(t, 3, v);
    }
}

/// `mac::smem_cmem`: `ACx = ACx ∘ Smem × Cmem`, T3 loaded with `U`; returns `Smem`'s address and its word (the delay
/// form's to copy).
fn smem_cmem<B: C55xBus>(t: &mut Tx, o: &Op<B>, how: Acc) -> Translated<(Val, Val)> {
    let d = o.f(b'd') as u8;
    let (se, ce) = ea::smem_cmem(t, o)?;
    let (sv, cv) = (t.read(se), t.read(ce));
    let m = dm_of(t)?;
    let acc = ac(t, d);
    let (i1, i2) = (t.b.sext(sv, 16), t.b.sext(cv, 16));
    let p = dp::mpy(t, i1, i2, m);
    out(t, d, how, acc, p, m, o.f(b'r') == 1)?;
    t3(t, o, sv);
    Ok((se, sv))
}

/// `mac::xy_hi`: `ACn = (Xmem << #16) ± (Ymem << #16)`, the first through the signed shifter (its overflow detected
/// unless C54CM = 1), the second added or subtracted by [`shift_add`], CARRY by M40.
fn xy_hi(t: &mut Tx, n: u8, xv: Val, yv: Val, sub: bool, m: Dm) -> Translated<()> {
    let px = dp::w40(t, xv, m.sxmd);
    let (sh, _) = dp::sfts(t, px, 16, m.m40_c54(), m.sxmd)?;
    let a = dp::stage(t, n, sh, m.m40, m.satd, !m.c54cm)?;
    let py = dp::w40(t, yv, m.sxmd);
    shift_add(t, n, a, py, Val::C(16), sub, Carry::Update, m)
}

/// `ADD[R]V`, `SQA[R]`, `SQS[R]`, `MPY[R]`, `SQR[R] [ACx,] ACy`.
fn macs<B: C55xBus>(t: &mut Tx, o: &Op<B>, bits: &str, acs: u8, acd: u8) -> Translated<()> {
    let m = dm_of(t)?;
    let a = ac(t, acs);
    let h = dp::hi17(t, a);
    let acc = ac(t, acd);
    let rnd = o.f(b'r') == 1;
    match bits {
        "0101010E ddss000r" => {
            // |ACx(32-16)| through the MAC: times 1 or 1FFFFh by its sign
            let neg = t.b.lts(h, Val::C(0));
            let k = t.b.select(neg, Val::C(-1), Val::C(1));
            let p = dp::mpy(t, h, k, m);
            out(t, acd, Acc::Add, acc, p, m, rnd)
        }
        "0101010E ddss011r" => {
            let hd = dp::hi17(t, acc);
            let p = dp::mpy(t, hd, h, m);
            out(t, acd, Acc::None, Val::C(0), p, m, rnd)
        }
        _ => {
            let p = dp::mpy(t, h, h, m);
            let how = match bits {
                "0101010E ddss001r" => Acc::Add,
                "0101010E ddss010r" => Acc::Sub,
                _ => Acc::None,
            };
            out(t, acd, how, acc, p, m, rnd)
        }
    }
}

/// `LMS`, `SQDST`, `ABDST`, `FIRSADD`, `FIRSSUB`.
fn dual_mac<B: C55xBus>(t: &mut Tx, o: &Op<B>, bits: &str, acd: u8) -> Translated<()> {
    let firs = bits.starts_with("10000101");
    let (xv, yv, cv) = if firs {
        let (ax, ay, ac_) = ea::dual_cmem(t, o)?;
        (t.read(ax), t.read(ay), Some(t.read(ac_)))
    } else {
        let (ax, ay) = ea::dual(t, o, Size::Word)?;
        (t.read(ax), t.read(ay), None)
    };
    let (axn, ayn) = (acd, o.f(b'b') as u8);
    dp::two_results(axn, ayn)?;
    let m = dm_of(t)?;
    let rnd = o.f(b'r') == 1;
    let (a0, acc) = (ac(t, axn), ac(t, ayn));
    if let Some(cv) = cv {
        // FIRS: ACy = ACy + ACx(32-16) x Cmem, ACx = (Xmem << #16) +/- (Ymem << #16), T3 = Xmem with U
        let h = dp::hi17(t, a0);
        let c = dp::in17(t, cv, false);
        let p = dp::mpy(t, h, c, m);
        out(t, ayn, Acc::Add, acc, p, m, rnd)?;
        xy_hi(t, axn, xv, yv, bits.ends_with("ddx1bbUr"), m)?;
        t3(t, o, xv);
        return Ok(());
    }
    match &bits[bits.len() - 8..] {
        "110xxxxr" => {
            // LMS: ACy = ACy + Xmem x Ymem; ACx = round(ACx + (Xmem << #16)), CARRY, by the opcode's %
            let (i1, i2) = (dp::in17(t, xv, false), dp::in17(t, yv, false));
            let p = dp::mpy(t, i1, i2, m);
            out(t, ayn, Acc::Add, acc, p, m, false)?;
            let px = dp::w40(t, xv, m.sxmd);
            let (sh, _) = dp::sfts(t, px, 16, m.m40_c54(), m.sxmd)?;
            let b = dp::stage(t, axn, sh, m.m40, m.satd, !m.c54cm)?;
            let c = dp::carry_add(t, a0, b, Val::C(0), m.m40);
            t.set_flag(Mode::Carry, c)?;
            let (va, vb) = (dp::val(t, a0), dp::val(t, b));
            let s = t.b.add(va, vb);
            dp::finish_r(t, axn, s, m.m40, m.satd, rnd.then_some(m.rdm), !m.c54cm)
        }
        tail => {
            // SQDST (1110), ABDST (1111): ACy = ACy + ACx(32-16)^2 or |ACx(32-16)|, ACx = (Xmem << #16) - (Ymem << #16)
            let h = dp::hi17(t, a0);
            let p = if tail == "1111xxxr" {
                let neg = t.b.lts(h, Val::C(0));
                let k = t.b.select(neg, Val::C(-1), Val::C(1));
                dp::mpy(t, h, k, m)
            } else {
                dp::mpy(t, h, h, m)
            };
            out(t, ayn, Acc::Add, acc, p, m, rnd)?;
            xy_hi(t, axn, xv, yv, true, m)
        }
    }
}

/// The D unit's MAC rows, an arm each; [`Unmade::Elsewhere`] for a row of another unit's.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let Decoded { bits, acs, acd, .. } = d;
    let made: Translated<()> = match bits {
        // the dual MACs (`mac::dual_mac`), 0x82-0x85 but the FIRS rows
        b if (b.starts_with("10000010 ")
            || b.starts_with("10000011 ")
            || b.starts_with("10000100 ")
            || b.starts_with("10000101 "))
            && b.ends_with("cc uwddbbgr")
            || (b.starts_with("1000001") || b.starts_with("1000010")) && b.ends_with("cc uwxxddgr") =>
        {
            let (first, second) = dual_mac_kind(b).ok_or(no("a dual MAC the translator does not know"))?;
            let (axa, aya, aca) = ea::dual_cmem(t, o)?;
            let xv = if first.is_some() { t.read(axa) } else { Val::C(0) };
            let yv = t.read(aya);
            let cv = t.read(aca);
            let m = dm_of(t)?.m40_if(o.f(b'g') == 1);
            let (ux, uc) = (o.f(b'u') == 1, o.f(b'w') == 1);
            let c = in17x(t, cv, uc, m.sxmd)?;
            let rnd = o.f(b'r') == 1;
            match first {
                Some(h1) => {
                    let (d, b) = (acd, o.f(b'b') as u8);
                    let (a1, a2) = (ac(t, d), ac(t, b));
                    let i1 = in17x(t, xv, ux, m.sxmd)?;
                    let p1 = dp::mpy(t, i1, c, m);
                    let i2 = in17x(t, yv, ux, m.sxmd)?;
                    let p2 = dp::mpy(t, i2, c, m);
                    dp::two_results(d, b)?;
                    out(t, d, h1, a1, p1, m, rnd)?;
                    out(t, b, second, a2, p2, m, rnd)
                }
                None => {
                    let a = ac(t, acd);
                    let i = in17x(t, yv, ux, m.sxmd)?;
                    let p = dp::mpy(t, i, c, m);
                    out(t, acd, second, a, p, m, rnd)
                }
            }
        }
        // MPYM, MACM, MASM … Xmem, Ymem (`mac::xy`)
        "10000110 mmmmmmnn nnnnxxdd 000guwUr"
        | "10000110 mmmmmmnn nnnnssdd 001guwUr"
        | "10000110 mmmmmmnn nnnnssdd 010guwUr"
        | "10000110 mmmmmmnn nnnnssdd 011guwUr" => {
            let how = match &bits[27..30] {
                "000" => Acc::None,
                "001" => Acc::Add,
                "010" => Acc::AddShr,
                _ => Acc::Sub,
            };
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let (xv, yv) = (t.read(ax), t.read(ay));
            let m = dm_of(t)?.m40_if(o.f(b'g') == 1);
            let a = in17x(t, xv, o.f(b'u') == 1, m.sxmd)?;
            let b = in17x(t, yv, o.f(b'w') == 1, m.sxmd)?;
            let acc = ac(t, acs);
            let p = dp::mpy(t, a, b, m);
            out(t, acd, how, acc, p, m, o.f(b'r') == 1)?;
            t3(t, o, xv);
            Ok(())
        }
        // MPYM[R][U] [T3 = ]Smem, Tx, ACx
        "11010011 MMMMMMMM Urddu1tt" => {
            let sv = word(t, o)?;
            let m = dm_of(t)?;
            let u = o.f(b'u') == 1;
            let tf = Field::T[o.f(b't') as usize & 3];
            let tv = t.rd(tf);
            let (i1, i2) = (dp::in17(t, tv, u), dp::in17(t, sv, u));
            let p = dp::mpy(t, i1, i2, m);
            let p = if u { t.b.and(p, Val::C(0xFFFF_FFFF)) } else { p };
            out(t, acd, Acc::None, Val::C(0), p, m, o.f(b'r') == 1)?;
            t3(t, o, sv);
            Ok(())
        }
        // MACM[R], MASM[R] [T3 = ]Smem, Tx, [ACx,] ACy (`smem_t`)
        "11010100 MMMMMMMM Urddttss" | "11010101 MMMMMMMM Urddttss" => {
            let sv = word(t, o)?;
            let m = dm_of(t)?;
            let tf = Field::T[o.f(b't') as usize & 3];
            let tv = t.rd(tf);
            let i1 = t.b.sext(tv, 16);
            let i2 = t.b.sext(sv, 16);
            let p = dp::mpy(t, i1, i2, m);
            let acc = ac(t, acs);
            let how = if bits.starts_with("11010100") {
                Acc::Add
            } else {
                Acc::Sub
            };
            out(t, acd, how, acc, p, m, o.f(b'r') == 1)?;
            t3(t, o, sv);
            Ok(())
        }
        // MAC[R] ACx, Tx, ACy / MAS / MPY (`mac_t`)
        "0101011E ddsstt0r" | "0101011E ddsstt1r" | "0101100E ddsstt0r" => {
            let m = dm_of(t)?;
            let a = ac(t, acs);
            let h = dp::hi17(t, a);
            let tf = Field::T[o.f(b't') as usize & 3];
            let tv = t.rd(tf);
            let tv = t.b.sext(tv, 16);
            let p = dp::mpy(t, h, tv, m);
            let acc = ac(t, acd);
            let how = match bits {
                "0101011E ddsstt0r" => Acc::Add,
                "0101011E ddsstt1r" => Acc::Sub,
                _ => Acc::None,
            };
            out(t, acd, how, acc, p, m, o.f(b'r') == 1)
        }
        // MAC[R] ACy, Tx, ACx, ACy (`mac_acy_t`)
        "0101100E ddsstt1r" => {
            let m = dm_of(t)?;
            let a = ac(t, acd);
            let h = dp::hi17(t, a);
            let tf = Field::T[o.f(b't') as usize & 3];
            let tv = t.rd(tf);
            let tv = t.b.sext(tv, 16);
            let p = dp::mpy(t, h, tv, m);
            let acc = ac(t, acs);
            out(t, acd, Acc::Add, acc, p, m, o.f(b'r') == 1)
        }
        // MPYM, MACM, MASM[R] [T3 = ]Smem, Cmem, ACx (`mac::smem_cmem`, not the delay form)
        "11010001 MMMMMMMM Urdd00cc" | "11010001 MMMMMMMM Urdd01cc" | "11010001 MMMMMMMM Urdd10cc" => {
            let how = match &bits[22..24] {
                "00" => Acc::None,
                "01" => Acc::Add,
                _ => Acc::Sub,
            };
            t.low_read = t.rev2();
            let made = smem_cmem(t, o, how);
            t.low_read = false;
            made.map(|_| ())
        }
        // MACM[R]Z [T3 = ]Smem, Cmem, ACx (`mac::smem_cmem`'s delay form): the word copied to the next in its page too
        "11010000 MMMMMMMM Urddxxcc" if t.rev2() => {
            let (at, v) = smem_cmem(t, o, Acc::Add)?;
            a::delay(t, at, v)
        }
        // MPYM/MACM/MASM[R] [T3 = ]Xmem, Tx, ACy :: MOV HI(ACx << T2), Ymem (`mac::mac_store`)
        "10000111 mmmmmmnn nnnnssdd 000xttUr"
        | "10000111 mmmmmmnn nnnnssdd 001xttUr"
        | "10000111 mmmmmmnn nnnnssdd 010xttUr" => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let xv = t.read(ax);
            let m = dm_of(t)?;
            if m.c54cm {
                return Err(no("C54CM").into());
            }
            let src_acc = ac(t, acs);
            let st = hi_shift_t2(t, src_acc, m)?;
            let tf = Field::T[o.f(b't') as usize & 3];
            let tv = t.rd(tf);
            let (i1, i2) = (t.b.sext(tv, 16), t.b.sext(xv, 16));
            let p = dp::mpy(t, i1, i2, m);
            let acc = ac(t, acd);
            let how = match &bits[27..30] {
                "000" => Acc::None,
                "001" => Acc::Add,
                _ => Acc::Sub,
            };
            out(t, acd, how, acc, p, m, o.f(b'r') == 1)?;
            t3(t, o, xv);
            t.write(ay, st)
        }
        // MACM/MASM[R] [T3 = ]Xmem, Tx, ACx :: MOV Ymem << #16, ACy (`mac::mac_load`)
        "10000110 mmmmmmnn nnnnddbb 100xttUr" | "10000110 mmmmmmnn nnnnddbb 101xttUr" => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            let (xv, yv) = (t.read(ax), t.read(ay));
            let (axn, ayn) = (acd, o.f(b'b') as u8);
            dp::two_results(axn, ayn)?;
            let m = dm_of(t)?;
            let tf = Field::T[o.f(b't') as usize & 3];
            let tv = t.rd(tf);
            let (i1, i2) = (t.b.sext(tv, 16), t.b.sext(xv, 16));
            let p = dp::mpy(t, i1, i2, m);
            let acc = ac(t, axn);
            let how = if bits.ends_with("100xttUr") { Acc::Sub } else { Acc::Add };
            out(t, axn, how, acc, p, m, o.f(b'r') == 1)?;
            load_hi(t, ayn, yv, m)?;
            t3(t, o, xv);
            Ok(())
        }
        // MPYK[R] K, [ACx,] ACy; MACK[R] Tx, K, [ACx,] ACy
        "0001111E KKKKKKKK ssddxx0r"
        | "01111001 KKKKKKKK KKKKKKKK ssddxx0r"
        | "0001111E KKKKKKKK ssddtt1r"
        | "01111001 KKKKKKKK KKKKKKKK ssddtt1r" => {
            let m = dm_of(t)?;
            let k = Val::C(i64::from(o.fs(b'K')));
            if bits.ends_with("xx0r") {
                let a = ac(t, acs);
                let h = dp::hi17(t, a);
                let p = dp::mpy(t, h, k, m);
                out(t, acd, Acc::None, Val::C(0), p, m, o.f(b'r') == 1)
            } else {
                let tf = Field::T[o.f(b't') as usize & 3];
                let tv = t.rd(tf);
                let tv = t.b.sext(tv, 16);
                let p = dp::mpy(t, tv, k, m);
                let acc = ac(t, acs);
                out(t, acd, Acc::Add, acc, p, m, o.f(b'r') == 1)
            }
        }
        // MACM/MASM/SQAM/SQSM/MPYM/SQRM [T3 = ]Smem, [ACx,] ACy (`mac::smem_acc`)
        "11010010 MMMMMMMM Urdd00ss"
        | "11010010 MMMMMMMM Urdd01ss"
        | "11010010 MMMMMMMM Urdd10ss"
        | "11010010 MMMMMMMM Urdd11ss"
        | "11010011 MMMMMMMM Urdd00ss"
        | "11010011 MMMMMMMM Urdd10xx" => {
            let sv = word(t, o)?;
            let m = dm_of(t)?;
            let (how, square) = match bits {
                "11010010 MMMMMMMM Urdd00ss" => (Acc::Add, false),
                "11010010 MMMMMMMM Urdd01ss" => (Acc::Sub, false),
                "11010010 MMMMMMMM Urdd10ss" => (Acc::Add, true),
                "11010010 MMMMMMMM Urdd11ss" => (Acc::Sub, true),
                "11010011 MMMMMMMM Urdd00ss" => (Acc::None, false),
                _ => (Acc::None, true),
            };
            let w = t.b.sext(sv, 16);
            let (p, acc) = if square {
                let p = dp::mpy(t, w, w, m);
                (p, ac(t, acs))
            } else {
                let a = ac(t, acs);
                let h = dp::hi17(t, a);
                let p = dp::mpy(t, w, h, m);
                (p, ac(t, acd))
            };
            out(t, acd, how, acc, p, m, o.f(b'r') == 1)?;
            t3(t, o, sv);
            Ok(())
        }
        // MPYMK[R] [T3 = ]Smem, K8, ACx; MACMK[R] [T3 = ]Smem, K8, [ACx,] ACy (`mac::smem_k8`)
        "11111000 MMMMMMMM KKKKKKKK xxddx0Ur" | "11111000 MMMMMMMM KKKKKKKK ssddx1Ur" => {
            let sv = word(t, o)?;
            let m = dm_of(t)?;
            let w = t.b.sext(sv, 16);
            let p = dp::mpy(t, w, Val::C(i64::from(o.fs(b'K'))), m);
            let (how, acc) = if bits.ends_with("x1Ur") {
                (Acc::Add, ac(t, acs))
            } else {
                (Acc::None, Val::C(0))
            };
            out(t, acd, how, acc, p, m, o.f(b'r') == 1)?;
            t3(t, o, sv);
            Ok(())
        }
        // ADD[R]V, SQA[R], SQS[R], MPY[R], SQR[R] [ACx,] ACy (`mac::addv`, `sq_rr`, `mpy_acc`)
        "0101010E ddss000r" | "0101010E ddss001r" | "0101010E ddss010r" | "0101010E ddss011r" | "0101010E ddss100r" => {
            macs(t, o, bits, acs, acd)
        }
        // LMS, SQDST, ABDST Xmem, Ymem, ACx, ACy; FIRSADD, FIRSSUB Xmem, Ymem, Cmem, ACx, ACy (`mac::lms`, `dist`, `firs`)
        "10000110 mmmmmmnn nnnnddbb 110xxxxr"
        | "10000110 mmmmmmnn nnnnddbb 1110xxxr" // not-a-model-name: an opcode bit pattern
        | "10000110 mmmmmmnn nnnnddbb 1111xxxr"
        | "10000101 mmmmmmnn nnnn11cc ddx0bbUr"
        | "10000101 mmmmmmnn nnnn11cc ddx1bbUr" => dual_mac(t, o, bits, acd),
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
