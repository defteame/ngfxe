// SPDX-License-Identifier: MPL-2.0

//! Loads, stores, register moves, the stack instructions, the swaps, the `mar` forms, the CPU-register loads and
//! stores, memory-to-memory moves and `delay` (SPRU375G pp. 5-176..5-256, 5-330..5-345, 5-430..5-462,
//! 5-492..5-503).

use crate::fault::Fault;
use crate::model::addr::Target;
use crate::model::alu::{self, DRes};
use crate::model::ctx::{Ctx, R, mmr_offset};
use crate::model::regs::{Reg, XReg, xcode};
use crate::model::status::Flag;
use crate::shared::{PageModel, Sym};

/// A store's shift of an accumulator (SPRU375G p. 5-434: "the input operand is shifted in the D-unit shifter
/// according to SXMD"): the 40-bit value, signed under SXMD, shifted exactly.
fn store_shift(ac: u64, n: i32, sxmd: bool) -> i128 {
    let x = if sxmd {
        i128::from(alu::sx(ac, 40))
    } else {
        i128::from(ac & alu::MASK40)
    };
    if n >= 0 { x << n } else { x >> (-n) }
}

/// `HI(ACn << T2)` as the parallel stores compute it (pp. 5-29, 5-185, 5-269): T2's count saturated to -32..31
/// (C54CM: 6 LSBs, modulo 16), the shift per SXMD, bits 31-16.
pub(super) fn hi_shifted_t2(c: &Ctx<'_>, n: u32) -> u16 {
    let (sh, _) = alu::tx_count(c.t(2), c.flag(Flag::C54cm));
    (store_shift(c.ac(n), sh, c.flag(Flag::Sxmd)) >> 16) as u16
}

/// `delay(Smem)`: the word written to the next address, circular addressing not applied (p. 5-212) -- in the same main
/// data page: "the two address register arithmetic units ARAU X and Y ... compute the two addresses Smem and Smem +
/// 1" (p. 5-212) \[C\], and an ARAU's address is a page's 16-bit offset, so the last word's next is the page's first
/// (not into the next page; the core wraps too).
pub(super) fn delay(c: &mut Ctx<'_>, w: u16) -> R {
    match c.smem()?.target {
        Target::Data(a) => c.wr(Target::Data((a & 0x7F_0000) | (a.wrapping_add(1) & 0xFFFF)), w),
        _ => Err(c.undef("delay() on an I/O address")),
    }
}

/// The saturating stores (pp. 5-439..5-447): the value (after shift and rounding) checked against the signed
/// 32-bit range, or the unsigned one under `uns`, and saturated to FF 8000 0000 / 00 7FFF FFFF or 00 FFFF FFFF.
fn sat32(v: i128, uns: bool) -> i128 {
    if uns {
        v.clamp(0, 0xFFFF_FFFF)
    } else {
        v.clamp(-0x8000_0000, 0x7FFF_FFFF)
    }
}

/// The value a saturating store starts from: the accumulator as unsigned under `uns`, else signed by SXMD
/// ("the sign is defined by bit 39 of the input operand and SXMD", p. 5-441).
fn sat_input(ac: u64, uns: bool, sxmd: bool) -> i128 {
    if !uns && sxmd {
        i128::from(alu::sx(ac, 40))
    } else {
        i128::from(ac & alu::MASK40)
    }
}

/// Stops when a byte access reaches an MMR (p. 5-455: "the DSP sends a hardware bus-error interrupt") or I/O space.
fn no_mmr_byte(c: &Ctx<'_>) -> R {
    match c.smem()?.target {
        Target::Data(a) if mmr_offset(c.cfg, a).is_some() => {
            Err(c.undef("a byte access to an MMR (a bus error, SPRU371F Table 6-19)"))
        }
        // "A readport() operand qualifier may be included in any instruction making a word single data memory access
        // Smem or Xmem" (SPRU375G p. 5-328; writeport() likewise) [C]: a byte access through readport()/writeport() is
        // no form the pages allow; the core stops too
        Target::Io(_) => {
            Err(c.undef("a byte access in I/O space: the port qualifiers qualify word accesses (SPRU375G p. 5-328)"))
        }
        _ => Ok(()),
    }
}

/// The stack's data address of pointer value `p` (`Rev2`: SPH's page; `Lead3Mdp`: page 0, US 6,658,578 Tables 26-28
/// \[R\]); a stack word in the MMR block stops (SPRU371F Table 6-20: stack accesses cannot reach the MMRs).
pub(crate) fn stack_target(c: &Ctx<'_>, p: u16) -> R<Target> {
    let page = match c.model() {
        PageModel::Rev2 => u32::from(c.st.sph & 0x7F),
        PageModel::Lead3Mdp => 0,
    };
    let a = page << 16 | u32::from(p);
    if mmr_offset(c.cfg, a).is_some() {
        return Err(c.undef("a stack access to the MMR block (a bus error, SPRU371F Table 6-20)"));
    }
    Ok(Target::Data(a))
}

/// Revision 2's `SP = SP + K8`: moves SP by `d` words, and SSP with it in the 32-bit stack configuration (SPRU371F
/// §4.2).
fn move_sp(c: &mut Ctx<'_>, d: i32) {
    let sp = c.st.sp.wrapping_add(d as u16);
    c.set(Reg::Sp, u64::from(sp));
    if c.st.stack_mode == 2 {
        let ssp = c.st.ssp.wrapping_add(d as u16);
        c.set(Reg::Ssp, u64::from(ssp));
    }
}

/// Pushes `words` (in stack order: `words[0]` at the new SP). The address stage has moved SP already
/// ([`super::stack_step`]): the words go at SP and above.
fn push_words(c: &mut Ctx<'_>, words: &[u16]) -> R {
    let sp = c.st.sp;
    for (i, w) in words.iter().enumerate() {
        let t = stack_target(c, sp.wrapping_add(i as u16))?;
        c.wr(t, *w)?;
    }
    Ok(())
}

/// Pops `n` words (in stack order): the ones below SP, which the address stage has moved past them
/// ([`super::stack_step`]).
fn pop_words(c: &mut Ctx<'_>, n: u16) -> R<[u16; 2]> {
    let base = c.st.sp.wrapping_sub(n);
    let mut out = [0u16; 2];
    for i in 0..n {
        let t = stack_target(c, base.wrapping_add(i))?;
        out[usize::from(i)] = c.rd(t)?;
    }
    Ok(out)
}

/// Writes the low part of a register as `pop` does: an accumulator gets bits 15-0 only (p. 5-333: bits 39-16
/// unchanged), an A-unit register the word.
fn pop_into(c: &mut Ctx<'_>, r: Reg, w: u16) {
    match r {
        Reg::Ac(n) => c.set_mask(Reg::Ac(n), 0xFFFF, u64::from(w)),
        _ => c.set16(r, w),
    }
}

/// The 23-bit value of an extended register (`Rev2`).
fn xget(c: &Ctx<'_>, x: XReg) -> u64 {
    match x {
        XReg::Ac(n) => c.ac(u32::from(n)),
        XReg::Xsp => u64::from(c.st.sph & 0x7F) << 16 | u64::from(c.st.sp),
        XReg::Xssp => u64::from(c.st.sph & 0x7F) << 16 | u64::from(c.st.ssp),
        XReg::Xdp => u64::from(c.st.dph & 0x7F) << 16 | u64::from(c.st.dp),
        XReg::Xcdp => u64::from(c.st.cdph & 0x7F) << 16 | u64::from(c.st.cdp),
        XReg::Xar(n) => u64::from(c.st.arh[usize::from(n)] & 0x7F) << 16 | u64::from(c.st.ar[usize::from(n)]),
    }
}

/// Writes an extended register's 23 bits (`Rev2`; SPH is written through XSP and XSSP, SPRU371F Table 2-8).
fn xset(c: &mut Ctx<'_>, x: XReg, v: u64) {
    let (hi, lo) = ((v >> 16) & 0x7F, v & 0xFFFF);
    match x {
        XReg::Ac(n) => c.set_ac(u32::from(n), v & alu::MASK40),
        XReg::Xsp => {
            c.set(Reg::Sph, hi);
            c.set(Reg::Sp, lo);
        }
        XReg::Xssp => {
            c.set(Reg::Sph, hi);
            c.set(Reg::Ssp, lo);
        }
        XReg::Xdp => {
            c.set(Reg::Dph, hi);
            c.set(Reg::Dp, lo);
        }
        XReg::Xcdp => {
            c.set(Reg::Cdph, hi);
            c.set(Reg::Cdp, lo);
        }
        XReg::Xar(n) => {
            c.set(Reg::Arh(n), hi);
            c.set(Reg::Ar(n), lo);
        }
    }
}

/// The register of a CPU-register load or store row of the `0xDC`/`0xE5` families (Tables 5-1 p. 5-206 and 5-6
/// p. 5-461).
fn cpu_reg(row: u16) -> Option<Reg> {
    Some(match row {
        260 | 315 => Reg::Dp,
        261 | 316 => Reg::Cdp,
        262 | 317 => Reg::Bsa(0),
        263 | 318 => Reg::Bsa(1),
        264 | 319 => Reg::Bsa(2),
        265 | 320 => Reg::Bsa(3),
        266 | 321 => Reg::Bsa(4),
        267 | 322 => Reg::Sp,
        268 | 323 => Reg::Ssp,
        269 | 324 => Reg::Bk(0),
        270 | 325 => Reg::Bk(1),
        271 | 326 => Reg::Bk(2),
        272 | 327 => Reg::Dph,
        273 | 328 => Reg::Pdp,
        274 | 329 => Reg::Csr,
        275 | 330 => Reg::Brc0,
        276 | 331 => Reg::Brc1,
        277 | 332 => Reg::Trn(0),
        278 | 333 => Reg::Trn(1),
        _ => return None,
    })
}

pub(super) fn run(c: &mut Ctx<'_>) -> R {
    match c.row() {
        1000.. => delta(c),
        30..=32 | 36..=38 | 33..=35 | 39..=41 | 150 | 231 | 354 => mar(c),
        42 | 43 | 44..=49 | 151..=159 | 99 => cpu_imm(c),
        56 | 69 | 70 | 73 | 76..=81 | 108 | 109..=114 | 212 | 132 => moves(c),
        146 | 167 | 149 => imm_loads(c),
        174 | 175 | 176 | 179 | 211 => dual(c),
        229 | 230 | 282 | 292 | 293 | 294 | 300 | 301 | 389 | 260..=278 => smem_loads(c),
        358..=363 => long_loads(c),
        237
        | 238
        | 313
        | 314
        | 315..=333
        | 334
        | 392
        | 335
        | 336
        | 337
        | 338
        | 339
        | 340
        | 341
        | 390
        | 391
        | 342
        | 343
        | 344
        | 345
        | 346
        | 347
        | 348
        | 364 => stores(c),
        373 | 374 | 375 | 376 | 233 => mem2mem(c),
        67 | 68 | 102 | 103 | 104 | 105 | 106 | 107 | 232 | 234 | 235 | 236 | 311 | 312 => stack(c),
        _ => Err(c.undef("mov: row not handled")),
    }
}

/// Mar (address phase).
fn mar(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // mar(TAy + TAx), mar(TAy = TAx), mar(TAy - TAx) (pp. 5-230, 5-226, 5-234), both position variants
        30..=32 | 36..=38 => {
            let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
            let op = (row - 30) % 6;
            let s = c.r16(src);
            let d = c.r16(dst);
            let v = match op {
                1 => s,
                0 => mar_step(c, dst, d, i32::from(s as i16))?,
                _ => mar_step(c, dst, d, -i32::from(s as i16))?,
            };
            mar_write(c, dst, v)?;
        }
        // mar(TAx + P8), mar(TAx = P8), mar(TAx - P8) (pp. 5-232, 5-227, 5-236): P8 unsigned
        33..=35 | 39..=41 => {
            let (p, dst) = (c.f(Sym::PAbs, 0) as u16, c.freg(Sym::Fddd, 0));
            let op = (row - 33) % 6;
            let d = c.r16(dst);
            let v = match op {
                1 => p,
                0 => mar_step(c, dst, d, i32::from(p))?,
                _ => mar_step(c, dst, d, -i32::from(p))?,
            };
            mar_write(c, dst, v)?;
        }
        // mar(TAx = D16) (p. 5-228)
        150 => {
            let (d, dst) = (c.f(Sym::DAbs, 0) as u16, c.freg(Sym::Fddd, 0));
            mar_write(c, dst, d)?;
        }
        // mar(Smem) (p. 5-214): the modification is the address stage's
        231 => {}
        // XAdst = mar(Smem) (p. 5-238): the effective address into the extended register (a `Rev2` row)
        354 => {
            let x = xcode(c.f(Sym::Xddd, 0));
            let r = c.smem()?;
            // "The premodification or postmodification of the auxiliary register (ARx), the use of *port(#K), and the
            // use of the readport() or writeport() qualifier is not supported for this instruction" (SPRU375G p.
            // 5-238) [C]: a modifying operand stops as the I/O ones do
            if r.ptr.is_some() {
                return Err(c.undef("XAdst = mar(Smem) with a pre- or post-modifying operand (SPRU375G p. 5-238)"));
            }
            let a = match r.target {
                Target::Data(a) => a,
                _ => return Err(c.undef("XAdst = mar(Smem) with an I/O or bit target")),
            };
            xset(c, x, u64::from(a));
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// CPU registers with immediates (address phase, pp. 5-207..5-208).
fn cpu_imm(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        42 => {
            let k = c.f(Sym::KUns, 0);
            c.set(Reg::Dph, u64::from(k));
        }
        43 => {
            let k = c.f(Sym::KUns, 0);
            c.set(Reg::Pdp, u64::from(k));
        }
        44..=49 => {
            let k = u64::from(c.f(Sym::KUns, 0));
            match row {
                44 => c.set(Reg::Bk(0), k),
                45 => c.set(Reg::Bk(1), k),
                46 => c.set(Reg::Bk(2), k),
                47 => c.set(Reg::Csr, k),
                48 => c.set(Reg::Brc0, k),
                _ => {
                    c.set(Reg::Brc1, k);
                    c.set(Reg::Brs1, k);
                }
            }
        }
        151..=159 => {
            let k = u64::from(c.f(Sym::KUns, 0));
            let r = match row {
                151 => Reg::Dp,
                152 => Reg::Ssp,
                153 => Reg::Cdp,
                154 => Reg::Bsa(0),
                155 => Reg::Bsa(1),
                156 => Reg::Bsa(2),
                157 => Reg::Bsa(3),
                158 => Reg::Bsa(4),
                _ => Reg::Sp,
            };
            c.set(r, k);
        }
        // SP = SP + K8 (p. 5-237, address phase); SSP too in revision 2's 32-bit stack configuration. The Lead3 moves
        // SP alone, as every write of SP outside the context switches does (`L3-STACK`) -- the firmware's vector-10
        // handler (A 04.08 0x01DA42) aligns SP around a call with a memory-mapped write and SP = SP + #1 and restores
        // it with SP = TAx, and returns home for either parity of SP only if the three writes move SSP alike, all or
        // none; all would put the system stack a fixed distance above SP, where main's 518-word frame has a callee's
        // return address land on a live local (0x424307). Found by the ISR runs; the core's delta, the same evidence
        // (the trace replay). No Lead3 reset selects the 32-bit configuration (`L3-STACK`); the branch keeps SP alone
        // in a state that carries it anyway (the differential's generators make such states)
        99 => {
            let k = alu::sx(u64::from(c.f(Sym::KSig, 0)), 8) as i32;
            if c.model() == PageModel::Lead3Mdp {
                let sp = c.st.sp.wrapping_add(k as u16);
                c.set(Reg::Sp, u64::from(sp));
            } else {
                move_sp(c, k);
            }
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// Register moves.
fn moves(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // dst = src (p. 5-240)
        56 => {
            let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
            match dst {
                Reg::Ac(d) => {
                    let v = c.d_operand(src);
                    c.d_store(u32::from(d), v);
                }
                _ => {
                    let v = c.r16(src);
                    c.set16(dst, v);
                }
            }
        }
        // dst = k4, dst = -k4 (pp. 5-200, 5-201)
        69 | 70 => {
            let k = c.f(Sym::KUns, 0) as i64;
            let dst = c.freg(Sym::Fddd, 0);
            let v = if row == 70 { -k } else { k };
            match dst {
                Reg::Ac(d) => c.set_ac(u32::from(d), alu::wrap40(i128::from(v))),
                _ => c.set16(dst, v as u16),
            }
        }
        // TAx = HI(ACx) (p. 5-239)
        73 => {
            let (sx, dst) = (c.f(Sym::AccSrc, 0), c.freg(Sym::Fddd, 0));
            let v = (c.ac(sx) >> 16) as u16;
            c.set16(dst, v);
        }
        // TAx = SP, SSP, CDP, BRC0, BRC1, RPTC (p. 5-245)
        76..=81 => {
            let dst = c.freg(Sym::Fddd, 0);
            let v = match row {
                76 => c.st.sp,
                77 => c.st.ssp,
                78 => c.st.cdp,
                79 => c.st.brc0,
                80 => c.st.brc1,
                _ => c.st.rptc,
            };
            c.set16(dst, v);
        }
        // HI(ACx) = TAx (p. 5-242): ACx = TAx << 16, TAx extended by SXMD into bits 39-16 and bits 15-0 cleared, the
        // overflow detected per M40 into ACOVx and saturated per SATD, in both page models (`L3-MOV-HI-TA` [D]). The
        // page is silent on ACx(15-0); the sibling load into an accumulator's high part, `pair(HI(ACx)) = Lmem`, clears
        // them in its example (p. 5-188) [C], and the firmware's compiled idioms -- a 32-bit value built from its
        // halves, a fractional division whose quotient bits enter at bit 0 -- need them cleared (the register's
        // evidence) [C].
        108 => {
            let (src, dx) = (c.freg(Sym::Fsss, 0), c.f(Sym::AccDst, 0));
            let exact = alu::ext16(c.r16(src), c.flag(Flag::Sxmd), false) << 16;
            c.d_store(dx, exact);
        }
        // SP, SSP, CDP, CSR, BRC1 (and BRS1), BRC0 = TAx (p. 5-243)
        109..=114 => {
            let v = u64::from(c.r16(c.freg(Sym::Fsss, 0)));
            match row {
                109 => c.set(Reg::Sp, v),
                110 => c.set(Reg::Ssp, v),
                111 => c.set(Reg::Cdp, v),
                112 => c.set(Reg::Csr, v),
                113 => {
                    c.set(Reg::Brc1, v);
                    c.set(Reg::Brs1, v);
                }
                _ => c.set(Reg::Brc0, v),
            }
        }
        // xdst = xsrc (p. 5-247; a `Rev2` row)
        212 => {
            let (s, d) = (xcode(c.f(Sym::Xsss, 0)), xcode(c.f(Sym::Xddd, 0)));
            match (s, d) {
                (XReg::Ac(_), XReg::Ac(_)) => {
                    // "When both the source register (xsrc) and the destination register (xdst) are accumulators, the
                    // Move Accumulator Content instruction (dst = src) is assembled" (SPRU375G p. 5-247): this
                    // encoding with two accumulators is never assembled, and nothing gives its behaviour [U]; the core
                    // stops too
                    return Err(c.undef("xdst = xsrc with two accumulators: never assembled (SPRU375G p. 5-247)"));
                }
                (XReg::Ac(a), x) => {
                    let v = c.ac(u32::from(a)) & 0x7F_FFFF;
                    xset(c, x, v);
                }
                (x, XReg::Ac(b)) => {
                    let v = xget(c, x) & 0x7F_FFFF;
                    c.set_ac(u32::from(b), v);
                }
                (x, y) => {
                    let v = xget(c, x) & 0x7F_FFFF;
                    xset(c, y, v);
                }
            }
        }
        132 => swap(c)?,
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// The result of a load through the D-unit shifter by `#SHIFTW` (`ACx = low_byte(Smem) << #SHIFTW`, `high_byte`,
/// `ACx = uns(Smem) << #SHIFTW`): with C54CM = 1 "no overflow detection, report, and saturation is done after the
/// shifting operation" (SPRU375G pp. 5-178, 5-179, 5-182 \[C\]) and a load has no other operation, so the shifted value
/// is loaded as it is, as row 282 does, and no ACOVx is reported; otherwise M40 and SATD decide.
fn shifted_load(c: &Ctx<'_>, v: i128, shift_ovf: bool) -> DRes {
    let m = c.modes();
    if m.c54cm {
        return DRes {
            value: alu::wrap40(v),
            ovf: false,
        };
    }
    let r = alu::d_result(v, m.m40, m.satd);
    DRes {
        value: r.value,
        ovf: r.ovf || shift_ovf,
    }
}

/// Immediate loads.
fn imm_loads(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // ACx = K16 << #SHFT (p. 5-192): no overflow reported
        146 => {
            let (k, dx, n) = (c.f(Sym::KSig, 0) as u16, c.f(Sym::AccDst, 0), c.f(Sym::Shift4, 0));
            let v = alu::ext16(k, c.flag(Flag::Sxmd), false) << n;
            c.set_ac(dx, alu::wrap40(v));
        }
        // ACx = K16 << #16 (p. 5-191): overflow detection
        167 => {
            let (k, dx) = (c.f(Sym::KSig, 0) as u16, c.f(Sym::AccDst, 0));
            let v = load16(c, k, false);
            c.d_store(dx, v);
        }
        // dst = K16 (p. 5-202)
        149 => {
            let (k, dst) = (c.f(Sym::KSig, 0) as u16, c.freg(Sym::Fddd, 0));
            match dst {
                Reg::Ac(d) => {
                    let v = alu::ext16(k, c.flag(Flag::Sxmd), false);
                    c.set_ac(u32::from(d), alu::wrap40(v));
                }
                _ => c.set16(dst, k),
            }
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// The dual-access moves.
fn dual(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // dbl(Ymem) = dbl(Xmem) (p. 5-253)
        174 => {
            let (x, y) = (c.ops.x.map(|o| o.target), c.ops.y.map(|o| o.target));
            let (Some(x), Some(y)) = (x, y) else {
                return Err(c.undef("dual operands missing"));
            };
            let v = c.rd32(x)?;
            c.wr32(y, v)?;
        }
        // Ymem = Xmem (p. 5-254)
        175 => {
            let v = c.rd_op(b'x')?;
            c.wr_op(b'y', v)?;
        }
        // Xmem = LO(ACx), Ymem = HI(ACx) (p. 5-449)
        176 => {
            let sx = c.f(Sym::AccSrc, 0);
            let v = c.ac(sx);
            c.wr_op(b'x', v as u16)?;
            c.wr_op(b'y', (v >> 16) as u16)?;
        }
        // LO(ACx) = Xmem, HI(ACx) = Ymem (p. 5-184): the high part extended to 24 bits by SXMD, overflow at bit 31,
        // SATD saturates the high part to 00 7FFFh (C54CM: no saturation)
        179 => {
            let dx = c.f(Sym::AccDst, 0);
            let (xv, yv) = (c.rd_op(b'x')?, c.rd_op(b'y')?);
            let m = c.modes();
            let hi = alu::ext16(yv, m.sxmd, false);
            let ovf = !(-0x8000..=0x7FFF).contains(&hi);
            let hi24: u64 = if ovf && m.satd && !m.c54cm {
                0x00_7FFF
            } else {
                (hi as u64) & 0xFF_FFFF
            };
            c.set_ac(dx, hi24 << 16 | u64::from(xv));
            c.acov(dx, ovf);
        }
        // ACy = Xmem << #16, Ymem = HI(ACx << T2) (p. 5-185)
        211 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let xv = c.rd_op(b'x')?;
            let stored = hi_shifted_t2(c, sx);
            let v = load16(c, xv, false);
            c.d_store(dy, v);
            c.wr_op(b'y', stored)?;
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// Smem loads.
fn smem_loads(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // dst = Smem (p. 5-194)
        229 => {
            let dst = c.freg(Sym::Fddd, 0);
            let w = c.rd_smem()?;
            match dst {
                Reg::Ac(d) => {
                    let v = alu::ext16(w, c.flag(Flag::Sxmd), false);
                    c.set_ac(u32::from(d), alu::wrap40(v));
                }
                _ => c.set16(dst, w),
            }
        }
        // ACx = Smem << #16 (p. 5-180)
        230 => {
            let dx = c.f(Sym::AccDst, 0);
            let w = c.rd_smem()?;
            let v = load16(c, w, false);
            c.d_store(dx, v);
        }
        // ACx = rnd(Smem << Tx) (p. 5-177)
        282 => {
            let (dx, t) = (c.f(Sym::AccDst, 0), c.f(Sym::TSrc, 0));
            let rnd = c.f(Sym::Rnd, 0) == 1;
            let w = c.rd_smem()?;
            let (n, clamp) = c.tx_shift(t);
            let (v, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), false), n, clamp);
            let m = c.modes();
            let v = if rnd { alu::round(v, m.rdm, false) } else { v };
            // C54CM = 1: "no overflow detection, report, and saturation is done after the shifting operation", and a
            // load has no other operation [S: the rounding is the shifter's, p. 5-177]
            let mut r = if m.c54cm {
                DRes {
                    value: alu::wrap40(v),
                    ovf: false,
                }
            } else {
                alu::d_result(v, m.m40, m.satd)
            };
            if rnd {
                r.value &= !0xFFFF;
            }
            c.put_d(
                dx,
                DRes {
                    value: r.value,
                    ovf: r.ovf || ovf,
                },
            );
        }
        // dst = uns(high_byte(Smem)), dst = uns(low_byte(Smem)) (pp. 5-195, 5-197)
        292 | 293 => {
            no_mmr_byte(c)?;
            let (dst, uns) = (c.freg(Sym::Fddd, 0), c.f(Sym::Uns, 0) == 1);
            let w = c.rd_smem()?;
            let b = if row == 292 { w >> 8 } else { w & 0xFF };
            match dst {
                Reg::Ac(d) => {
                    let v = if uns || !c.flag(Flag::Sxmd) {
                        i128::from(b)
                    } else {
                        i128::from(b as u8 as i8)
                    };
                    c.set_ac(u32::from(d), alu::wrap40(v));
                }
                _ => {
                    let v = if uns { b } else { b as u8 as i8 as i16 as u16 };
                    c.set16(dst, v);
                }
            }
        }
        // ACx = uns(Smem) (p. 5-181)
        294 => {
            let (dx, uns) = (c.f(Sym::AccDst, 0), c.f(Sym::Uns, 0) == 1);
            let w = c.rd_smem()?;
            let v = alu::ext16(w, c.flag(Flag::Sxmd), uns);
            c.set_ac(dx, alu::wrap40(v));
        }
        // ACx = low_byte(Smem) << #SHIFTW, high_byte (pp. 5-178, 5-179): the byte extended by SXMD
        300 | 301 => {
            no_mmr_byte(c)?;
            let dx = c.f(Sym::AccDst, 0);
            let n = c.shiftw();
            let w = c.rd_smem()?;
            let b = if row == 301 { w >> 8 } else { w & 0xFF };
            let v = if c.flag(Flag::Sxmd) {
                i128::from(b as u8 as i8)
            } else {
                i128::from(b)
            };
            let (v, ovf) = c.pre_shift(v, n, false);
            c.put_d(dx, shifted_load(c, v, ovf));
        }
        // ACx = uns(Smem) << #SHIFTW (p. 5-182)
        389 => {
            let (uns, dx) = (c.f(Sym::Uns, 0) == 1, c.f(Sym::AccDst, 0));
            let n = c.shiftw();
            let w = c.rd_smem()?;
            let (v, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), uns), n, false);
            c.put_d(dx, shifted_load(c, v, ovf));
        }
        // CPU register = Smem (pp. 5-204..5-206): zero-extended to the register; BRC1 also loads BRS1
        260..=278 => {
            let r = cpu_reg(row).ok_or_else(|| c.undef("cpu register row"))?;
            let w = u64::from(c.rd_smem()?);
            c.set(r, w);
            if r == Reg::Brc1 {
                c.set(Reg::Brs1, w);
            }
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// Long-word loads.
fn long_loads(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // RETA = dbl(Lmem) (p. 5-205): bits 31-24 into CFCT, 23-0 into RETA
        358 => {
            let l = c.rd_lmem()?;
            c.set(Reg::Cfct, u64::from(l >> 24));
            c.set(Reg::Reta, u64::from(l & 0xFF_FFFF));
        }
        // ACx = M40(dbl(Lmem)) (p. 5-183)
        359 => {
            let (dx, g) = (c.f(Sym::AccDst, 0), c.f(Sym::M40, 0) == 1);
            let l = c.rd_lmem()?;
            let m = c.modes();
            let v = if m.sxmd { i128::from(l as i32) } else { i128::from(l) };
            let r = alu::d_result(v, m.m40 || g, m.satd);
            c.put_d(dx, r);
        }
        // pair(HI(ACx)) = Lmem, pair(LO(ACx)) = Lmem (pp. 5-188, 5-189): AC0 or AC2 only
        360 | 361 => {
            let dx = c.f(Sym::AccDst, 0);
            if dx & 1 == 1 {
                return Err(c.undef("a pair() load into AC1 or AC3"));
            }
            let l = c.rd_lmem()?;
            let (hi, lo) = ((l >> 16) as u16, l as u16);
            let m = c.modes();
            for (n, w) in [(dx, hi), (dx + 1, lo)] {
                let v = alu::ext16(w, m.sxmd, false);
                if row == 360 {
                    // the word into bits 31-16, bits 15-0 cleared (p. 5-188's example); overflow only under C54CM
                    let v = v << 16;
                    let r = if m.c54cm {
                        alu::d_result(v, m.m40, m.satd)
                    } else {
                        DRes {
                            value: alu::wrap40(v),
                            ovf: false,
                        }
                    };
                    c.put_d(n, r);
                } else {
                    // the word into bits 15-0, extended by SXMD like `dst = Smem` [S]
                    c.set_ac(n, alu::wrap40(v));
                }
            }
        }
        // pair(TAx) = Lmem (p. 5-203): AR0/AR2/AR4/AR6, T0/T2
        362 => {
            let dst = c.freg(Sym::Fddd, 0);
            let next = pair_next(dst).ok_or_else(|| c.undef("pair(TAx) with an odd or accumulator register"))?;
            let l = c.rd_lmem()?;
            c.set16(dst, (l >> 16) as u16);
            c.set16(next, l as u16);
        }
        // XAdst = dbl(Lmem) (p. 5-209; a `Rev2` row)
        363 => {
            let x = xcode(c.f(Sym::Xddd, 0));
            let l = c.rd_lmem()?;
            match x {
                XReg::Ac(n) => c.set_ac(u32::from(n), u64::from(l & 0x7F_FFFF)),
                _ => xset(c, x, u64::from(l & 0x7F_FFFF)),
            }
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// Stores.
fn stores(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // Smem = HI(ACx) (p. 5-432)
        237 => {
            let sx = c.f(Sym::AccSrc, 0);
            let v = (c.ac(sx) >> 16) as u16;
            c.wr_smem(v)?;
        }
        // Smem = src (p. 5-454)
        238 => {
            let v = c.r16(c.freg(Sym::Fsss, 0));
            c.wr_smem(v)?;
        }
        // high_byte(Smem) = src, low_byte(Smem) = src (pp. 5-455, 5-456)
        313 | 314 => {
            no_mmr_byte(c)?;
            let b = c.r16(c.freg(Sym::Fsss, 0)) & 0xFF;
            let w = c.rd_smem()?;
            let nw = if row == 313 {
                (w & 0x00FF) | b << 8
            } else {
                (w & 0xFF00) | b
            };
            c.wr_smem(nw)?;
        }
        // Smem = CPU register (pp. 5-458..5-461)
        315..=333 => {
            let r = cpu_reg(row).ok_or_else(|| c.undef("cpu register row"))?;
            let v = c.reg(r) as u16;
            c.wr_smem(v)?;
        }
        // Smem = K8 (p. 5-211): sign-extended
        334 => {
            let k = alu::sx(u64::from(c.f(Sym::KSig, 0)), 8) as u16;
            c.wr_smem(k)?;
        }
        // Smem = K16 (p. 5-211)
        392 => {
            let k = c.f(Sym::KSig, 0) as u16;
            c.wr_smem(k)?;
        }
        // Smem = LO(ACx << Tx) (p. 5-434)
        335 => {
            let (sx, t) = (c.f(Sym::AccSrc, 0), c.f(Sym::TSrc, 0));
            let (n, _) = c.tx_shift(t);
            let v = store_shift(c.ac(sx), n, c.flag(Flag::Sxmd));
            c.wr_smem(v as u16)?;
        }
        // Smem = HI(rnd(ACx << Tx)) (p. 5-435), HI(saturate(uns(rnd(ACx << Tx)))) (p. 5-441)
        336 | 337 => {
            let (sx, t) = (c.f(Sym::AccSrc, 0), c.f(Sym::TSrc, 0));
            let rnd = c.f(Sym::Rnd, 0) == 1;
            let (n, _) = c.tx_shift(t);
            let v = if row == 336 {
                let v = store_shift(c.ac(sx), n, c.flag(Flag::Sxmd));
                if rnd {
                    alu::round(v, c.flag(Flag::Rdm), false)
                } else {
                    v
                }
            } else {
                sat_store(c, sx, n, rnd, c.f(Sym::Uns, 0) == 1)
            };
            c.wr_smem((v >> 16) as u16)?;
        }
        // Smem = HI(rnd(ACx)) (p. 5-433), HI(saturate(uns(rnd(ACx)))) (p. 5-439)
        338 | 339 => {
            let sx = c.f(Sym::AccSrc, 0);
            let rnd = c.f(Sym::Rnd, 0) == 1;
            let v = if row == 338 {
                let v = i128::from(alu::sx(c.ac(sx), 40));
                if rnd {
                    alu::round(v, c.flag(Flag::Rdm), false)
                } else {
                    v
                }
            } else {
                sat_store(c, sx, 0, rnd, c.f(Sym::Uns, 0) == 1)
            };
            c.wr_smem((v >> 16) as u16)?;
        }
        // Smem = LO(ACx << #SHIFTW), HI(ACx << #SHIFTW) (pp. 5-436, 5-437)
        340 | 341 => {
            let sx = c.f(Sym::AccSrc, 0);
            let n = c.shiftw();
            let v = store_shift(c.ac(sx), n, c.flag(Flag::Sxmd));
            let w = if row == 340 { v as u16 } else { (v >> 16) as u16 };
            c.wr_smem(w)?;
        }
        // Smem = HI(rnd(ACx << #SHIFTW)) (p. 5-438), HI(saturate(uns(rnd(ACx << #SHIFTW)))) (p. 5-443)
        390 | 391 => {
            let sx = c.f(Sym::AccSrc, 0);
            let n = c.shiftw();
            let rnd = c.f(Sym::Rnd, 0) == 1;
            let v = if row == 390 {
                let v = store_shift(c.ac(sx), n, c.flag(Flag::Sxmd));
                if rnd {
                    alu::round(v, c.flag(Flag::Rdm), false)
                } else {
                    v
                }
            } else {
                sat_store(c, sx, n, rnd, c.f(Sym::Uns, 0) == 1)
            };
            c.wr_smem((v >> 16) as u16)?;
        }
        // dbl(Lmem) = RETA (p. 5-461)
        342 => {
            let v = u32::from(c.st.cfct) << 24 | (c.st.reta & 0xFF_FFFF);
            c.wr_lmem(v)?;
        }
        // dbl(Lmem) = ACx (p. 5-445)
        343 => {
            let sx = c.f(Sym::AccSrc, 0);
            let v = c.ac(sx) as u32;
            c.wr_lmem(v)?;
        }
        // dbl(Lmem) = saturate(uns(ACx)) (p. 5-446)
        344 => {
            let (sx, uns) = (c.f(Sym::AccSrc, 0), c.f(Sym::Uns, 0) == 1);
            let v = sat32(sat_input(c.ac(sx), uns, c.flag(Flag::Sxmd)), uns);
            c.wr_lmem(v as u32)?;
        }
        // Lmem = pair(TAx) (p. 5-457)
        345 => {
            let src = c.freg(Sym::Fsss, 0);
            let next = pair_next(src).ok_or_else(|| c.undef("pair(TAx) with an odd or accumulator register"))?;
            let v = u32::from(c.r16(src)) << 16 | u32::from(c.r16(next));
            c.wr_lmem(v)?;
        }
        // HI(Lmem) = HI(ACx) >> #1, LO(Lmem) = LO(ACx) >> #1 (p. 5-448): each half shifted right, extended by SXMD
        346 => {
            let sx = c.f(Sym::AccSrc, 0);
            let v = c.ac(sx);
            let sxmd = c.flag(Flag::Sxmd);
            let half = |h: u16| if sxmd { ((h as i16) >> 1) as u16 } else { h >> 1 };
            let out = u32::from(half((v >> 16) as u16)) << 16 | u32::from(half(v as u16));
            c.wr_lmem(out)?;
        }
        // Lmem = pair(HI(ACx)), Lmem = pair(LO(ACx)) (pp. 5-451, 5-452): AC0 or AC2
        347 | 348 => {
            let sx = c.f(Sym::AccSrc, 0);
            if sx & 1 == 1 {
                return Err(c.undef("a pair() store from AC1 or AC3"));
            }
            let part = |v: u64| if row == 347 { (v >> 16) as u16 } else { v as u16 };
            let v = u32::from(part(c.ac(sx))) << 16 | u32::from(part(c.ac(sx + 1)));
            c.wr_lmem(v)?;
        }
        // dbl(Lmem) = XAsrc (a `Rev2` row)
        364 => store_extended(c)?,
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// Memory to memory.
fn mem2mem(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // Smem = coef(Cmem), coef(Cmem) = Smem (pp. 5-249, 5-250): not through BB, MMRs allowed
        373 | 374 => {
            let ct = c.ops.c.ok_or_else(|| c.undef("Cmem missing"))?.target;
            if row == 373 {
                let v = c.rd(ct)?;
                c.wr_smem(v)?;
            } else {
                let v = c.rd_smem()?;
                c.wr(ct, v)?;
            }
        }
        // Lmem = dbl(coef(Cmem)), dbl(coef(Cmem)) = Lmem (pp. 5-251, 5-252)
        375 | 376 => {
            let ct = c.ops.c.ok_or_else(|| c.undef("Cmem missing"))?.target;
            if row == 375 {
                let v = c.rd32(ct)?;
                c.wr_lmem(v)?;
            } else {
                let v = c.rd_lmem()?;
                c.wr32(ct, v)?;
            }
        }
        // delay(Smem) (p. 5-212)
        233 => {
            let w = c.rd_smem()?;
            delay(c, w)?;
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// The stack.
fn stack(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // push(src1, src2) (p. 5-340): SP -= 2, src1 at SP, src2 at SP + 1
        67 => {
            let (a, b) = (c.r16(c.freg(Sym::Fsss, 0)), c.r16(c.freg(Sym::Fddd, 0)));
            push_words(c, &[a, b])?;
        }
        // dst1, dst2 = pop() (p. 5-332)
        68 => {
            let (d1, d2) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
            if d1 == d2 {
                return Err(c.undef("dst1, dst2 = pop() with one register twice"));
            }
            let w = pop_words(c, 2)?;
            pop_into(c, d1, w[0]);
            pop_into(c, d2, w[1]);
        }
        // dst = pop() (p. 5-333)
        102 => {
            let d = c.freg(Sym::Fddd, 0);
            let w = pop_words(c, 1)?;
            pop_into(c, d, w[0]);
        }
        // ACx = dbl(pop()) (p. 5-335): bits 31-16 from SP, 15-0 from SP + 1, the guard bits kept
        103 => {
            let d = c.f(Sym::AccDst, 0);
            let w = pop_words(c, 2)?;
            c.set_mask(Reg::Ac(d as u8), 0xFFFF_FFFF, u64::from(w[0]) << 16 | u64::from(w[1]));
        }
        // push(src) (p. 5-341)
        104 => {
            let v = c.r16(c.freg(Sym::Fsss, 0));
            push_words(c, &[v])?;
        }
        // dbl(push(ACx)) (p. 5-343)
        105 => {
            let v = c.ac(c.f(Sym::AccSrc, 0));
            push_words(c, &[(v >> 16) as u16, v as u16])?;
        }
        // xdst = popboth() (p. 5-330; a `Rev2` row): bits 15-0 from SP, 31-16 from SSP; one word off each stack [S]
        106 => {
            let x = xcode(c.f(Sym::Xddd, 0));
            // the address stage has moved SP and SSP up past the two words ([`super::stack_step`]) and the load writes
            // xdst in the execute phase (SPRU371F Figure 1-7: "SP during pushes and pops" among the address phase's
            // registers) [C]: a stack pointer as xdst (XSP, XSSP, which the page lists) ends with the loaded value, not
            // a second write of one phase; the core loads it too
            let lo = c.rd(stack_target(c, c.st.sp.wrapping_sub(1))?)?;
            let hi = c.rd(stack_target(c, c.st.ssp.wrapping_sub(1))?)?;
            match x {
                XReg::Ac(n) => c.set_mask(Reg::Ac(n), 0xFFFF_FFFF, u64::from(hi) << 16 | u64::from(lo)),
                _ => xset(c, x, u64::from(hi & 0x7F) << 16 | u64::from(lo)),
            }
        }
        // pshboth(xsrc) (p. 5-338; a `Rev2` row)
        107 => {
            let x = xcode(c.f(Sym::Xsss, 0));
            let v = match x {
                XReg::Ac(n) => c.ac(u32::from(n)) & 0xFFFF_FFFF,
                _ => xget(c, x) & 0x7F_FFFF,
            };
            // the address stage has moved SP and SSP down to the two words ([`super::stack_step`])
            let (ts, tss) = (stack_target(c, c.st.sp)?, stack_target(c, c.st.ssp)?);
            c.wr(ts, v as u16)?;
            c.wr(tss, (v >> 16) as u16)?;
        }
        // push(Smem) (p. 5-344)
        232 => {
            let w = c.rd_smem()?;
            push_words(c, &[w])?;
        }
        // push(dbl(Lmem)) (p. 5-345)
        234 => {
            let l = c.rd_lmem()?;
            push_words(c, &[(l >> 16) as u16, l as u16])?;
        }
        // dbl(Lmem) = pop() (p. 5-337)
        235 => {
            let w = pop_words(c, 2)?;
            c.wr_lmem(u32::from(w[0]) << 16 | u32::from(w[1]))?;
        }
        // Smem = pop() (p. 5-336)
        236 => {
            let w = pop_words(c, 1)?;
            c.wr_smem(w[0])?;
        }
        // push(src, Smem) (p. 5-342)
        311 => {
            let v = c.r16(c.freg(Sym::Fsss, 0));
            let w = c.rd_smem()?;
            push_words(c, &[v, w])?;
        }
        // dst, Smem = pop() (p. 5-334)
        312 => {
            let d = c.freg(Sym::Fddd, 0);
            let w = pop_words(c, 2)?;
            pop_into(c, d, w[0]);
            c.wr_smem(w[1])?;
        }
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}

/// The pair partner of an A-unit register (AR0/2/4/6 and T0/T2 only, pp. 5-203, 5-457).
fn pair_next(r: Reg) -> Option<Reg> {
    match r {
        Reg::Ar(n) if n % 2 == 0 => Some(Reg::Ar(n + 1)),
        Reg::T(n) if n % 2 == 0 => Some(Reg::T(n + 1)),
        _ => None,
    }
}

/// A load's `<< #16` (pp. 5-180, 5-185, 5-191): the word extended by SXMD (or zero under `uns`) and shifted; the
/// caller's overflow test and saturation are the shift's ("equivalent to the signed shift instruction"; C54CM = 1
/// also detects, p. 5-180).
fn load16(c: &Ctx<'_>, w: u16, uns: bool) -> i128 {
    alu::ext16(w, c.flag(Flag::Sxmd), uns) << 16
}

/// The saturating store's value (pp. 5-439..5-444): the accumulator (unsigned under `uns`, else signed by SXMD),
/// shifted, rounded, then saturated to the 32-bit range when out of it. With C54CM = 1 "overflow detection at the
/// output of the shifter consists of checking if the sign of the input operand is identical to the most-significant
/// bits of the 40-bit result of the round operation": under `uns` bits 39-32 of the result against 0, otherwise bits
/// 39-31 against bit 39 of the input and SXMD, the saturation value by the input's sign (SPRU375G pp. 5-439, 5-442,
/// 5-444) \[C\], under C54CM too (not the exact value against the 32-bit range), as the core reads the pages.
fn sat_store(c: &Ctx<'_>, sx: u32, n: i32, rnd: bool, uns: bool) -> i128 {
    let (ac, sxmd) = (c.ac(sx), c.flag(Flag::Sxmd));
    let x = sat_input(ac, uns, sxmd);
    let v = if n >= 0 { x << n } else { x >> (-n) };
    let v = if rnd {
        alu::round(v, c.flag(Flag::Rdm), false)
    } else {
        v
    };
    if c.flag(Flag::C54cm) {
        let p = (v as u128 as u64) & alu::MASK40;
        let neg = !uns && sxmd && (ac >> 39) & 1 == 1;
        let ovf = if uns {
            p >> 32 != 0
        } else {
            p >> 31 != if neg { 0x1FF } else { 0 }
        };
        return match (ovf, uns, neg) {
            (false, _, _) => i128::from(alu::sx(p, 40)),
            (true, true, _) => 0xFFFF_FFFF,
            (true, false, false) => 0x7FFF_FFFF,
            (true, false, true) => -0x8000_0000,
        };
    }
    sat32(v, uns)
}

/// A `mar` addition or subtraction on `dst` (SPRU375G p. 5-230): an AR destination configured circular steps inside
/// its buffer (BK03 under C54CM, p. 5-231).
fn mar_step(c: &Ctx<'_>, dst: Reg, d: u16, step: i32) -> R<u16> {
    if let Reg::Ar(n) = dst
        && c.flag(Flag::Arlc(n))
    {
        let c54 = c.flag(Flag::C54cm);
        let bk = if n < 4 || c54 { c.st.bk[0] } else { c.st.bk[1] };
        return crate::model::addr::circ(c.cfg.model, d, step, bk, true).map_err(|w| c.undef(w));
    }
    Ok(d.wrapping_add(step as u16))
}

/// Writes a `mar` destination (an A-unit register; an accumulator code is not a `TAx`).
fn mar_write(c: &mut Ctx<'_>, dst: Reg, v: u16) -> R {
    match dst {
        Reg::Ac(_) => Err(c.undef("a mar() destination that is an accumulator")),
        _ => {
            c.set16(dst, v);
            Ok(())
        }
    }
}

/// The register pairs swap code `code` exchanges (Table 6-2 p. 6-20), or `None` for a reserved code.
pub(crate) fn swap_pairs(code: u32) -> Option<&'static [(Reg, Reg)]> {
    Some(match code {
        0x00 => &[(Reg::Ac(0), Reg::Ac(2))],
        0x01 => &[(Reg::Ac(1), Reg::Ac(3))],
        0x04 => &[(Reg::T(0), Reg::T(2))],
        0x05 => &[(Reg::T(1), Reg::T(3))],
        0x08 => &[(Reg::Ar(0), Reg::Ar(2))],
        0x09 => &[(Reg::Ar(1), Reg::Ar(3))],
        0x0C => &[(Reg::Ar(4), Reg::T(0))],
        0x0D => &[(Reg::Ar(5), Reg::T(1))],
        0x0E => &[(Reg::Ar(6), Reg::T(2))],
        0x0F => &[(Reg::Ar(7), Reg::T(3))],
        0x10 => &[(Reg::Ac(0), Reg::Ac(2)), (Reg::Ac(1), Reg::Ac(3))],
        0x14 => &[(Reg::T(0), Reg::T(2)), (Reg::T(1), Reg::T(3))],
        0x18 => &[(Reg::Ar(0), Reg::Ar(2)), (Reg::Ar(1), Reg::Ar(3))],
        0x1C => &[(Reg::Ar(4), Reg::T(0)), (Reg::Ar(5), Reg::T(1))],
        0x1E => &[(Reg::Ar(6), Reg::T(2)), (Reg::Ar(7), Reg::T(3))],
        0x2C => &[
            (Reg::Ar(4), Reg::T(0)),
            (Reg::Ar(5), Reg::T(1)),
            (Reg::Ar(6), Reg::T(2)),
            (Reg::Ar(7), Reg::T(3)),
        ],
        0x38 => &[(Reg::Ar(0), Reg::Ar(1))],
        _ => return None,
    })
}

/// The swaps (row 132; SPRU375G pp. 5-492..5-503). A reserved code stops.
fn swap(c: &mut Ctx<'_>) -> R {
    let pairs = swap_pairs(c.f(Sym::KUns, 0)).ok_or_else(|| c.undef("a reserved swap code (Table 6-2 p. 6-20)"))?;
    for (a, b) in pairs {
        let (va, vb) = (c.reg(*a), c.reg(*b));
        match (a, b) {
            (Reg::Ac(_), Reg::Ac(_)) => {
                c.set(*a, vb);
                c.set(*b, va);
            }
            _ => {
                c.set16(*a, vb as u16);
                c.set16(*b, va as u16);
            }
        }
    }
    Ok(())
}

/// `dbl(Lmem) = XAsrc` (p. 5-462), under either head: the upper 9 bits 0.
fn store_extended(c: &mut Ctx<'_>) -> R {
    let v = xget(c, xcode(c.f(Sym::Xsss, 0))) & 0x7F_FFFF;
    c.wr_lmem(v as u32)
}

/// The delta rows the register adopts: the Lead3's (`L3-MDP-K7`, `L3-MDP-LOAD`, `L3-MDP-STORE`, `L3-NOP16`), the page
/// registers MDP05/MDP67 loaded from a 7-bit constant or a data word, or stored, as the DPH family does DPH, and
/// `nop_16`, which does nothing; and the tools' form of a 23-bit register's store (`R2-XA-STORE`). Revision 2 has no
/// page register beside a pointer's own page part: a load there sets AR0H to AR5H, or AR6H and AR7H (`R2-MDP-LOAD`).
fn delta(c: &mut Ctx<'_>) -> R {
    let f = crate::decode::delta_form(crate::shared::RowId(c.row())).ok_or_else(|| c.undef("mov: row not handled"))?;
    let page = if f.form == 0 { Reg::Mdp05 } else { Reg::Mdp67 };
    match f.id {
        "L3-MDP-K7" => {
            let k = c.f(Sym::KUns, 0);
            // The mutation tests' PageMask (the `faults` feature only): a page of 6 bits
            let mask = if c.cfg.fault(Fault::PageMask) { 0x3F } else { 0x7F };
            c.set(page, u64::from(k & mask));
        }
        "L3-MDP-LOAD" => {
            let v = u64::from(c.rd_smem()? & 0x7F);
            match (c.cfg.model, f.form) {
                (PageModel::Lead3Mdp, _) => c.set(page, v),
                (PageModel::Rev2, 0) => (0..6).for_each(|n| c.set(Reg::Arh(n), v)),
                (PageModel::Rev2, _) => (6..8).for_each(|n| c.set(Reg::Arh(n), v)),
            }
        }
        "L3-MDP-STORE" => {
            let v = c.reg(page) as u16;
            c.wr_smem(v)?;
        }
        "L3-NOP16" => {}
        "R2-XA-STORE" => store_extended(c)?,
        _ => return Err(c.undef("mov: row not handled")),
    }
    Ok(())
}
