// SPDX-License-Identifier: MPL-2.0

//! The data moves: `MOV Smem, dst` and its byte forms (SPRU374G p. 5-254), `MOV k4/-k4/K16, dst` (5-260),
//! `MOV dbl(Lmem), pair(TAx)` (5-264), `MOV K8/K16, Smem` (5-271), `MOV src, dst` (5-273), memory to memory
//! (5-281), `MOV src, Smem` and its byte forms (5-311), `MOV pair(TAx), dbl(Lmem)` (5-315), `DELAY` (5-150),
//! `SWAP`/`SWAPP`/`SWAP4` (5-493 to 5-503) \[C:doc\].

use crate::bus::C55xBus;
use crate::exec::{Ea, Exec, Seen};
use crate::predecode::Op;
use crate::regs::{AC_MASK, Reg};
use crate::status::Mode;
use crate::stop::Stop;
use crate::unit::ea::{self, Half, Size};
use crate::unit::{Table, d};

use super::{Ta, set_ar, ta, ta_get, ta_set};

/// The data moves' rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // ---- data moves
    t.on("11100110 MMMMMMMM KKKKKKKK", mov_k_smem);
    t.on("11111011 MMMMMMMM KKKKKKKK KKKKKKKK", mov_k_smem);
    t.on("1010DDDD MMMMMMMM", mov_smem_dst);
    t.on("11011111 MMMMMMMM DDDD000u", |x, o| mov_byte_dst(x, o, Half::High));
    t.on("11011111 MMMMMMMM DDDD001u", |x, o| mov_byte_dst(x, o, Half::Low));
    t.on("1100SSSS MMMMMMMM", mov_src_smem); // not-a-model-name: an opcode bit pattern
    t.on("11100101 MMMMMMMM SSSS01x0", |x, o| mov_src_byte(x, o, Half::High));
    t.on("11100101 MMMMMMMM SSSS01x1", |x, o| mov_src_byte(x, o, Half::Low));
    t.on("0011110E kkkkDDDD", |x, o| mov_imm_dst(x, o, i64::from(o.f(b'k'))));
    t.on("0011111E kkkkDDDD", |x, o| mov_imm_dst(x, o, -i64::from(o.f(b'k'))));
    t.on("01110110 KKKKKKKK KKKKKKKK DDDD10xx", mov_k16_dst);
    t.on("0010001E SSSSDDDD", mov_src_dst);
    t.on("11101101 MMMMMMMM DDDD111x", mov_dbl_pair);
    t.on("11101011 MMMMMMMM SSSS1100", mov_pair_dbl); // not-a-model-name: an opcode bit pattern
    t.on("10000000 mmmmmmnn nnnn01xx", mov_x_y);
    t.on("10000000 mmmmmmnn nnnn00xx", mov_dbl_x_y);
    t.on("11101111 MMMMMMMM xxxx00cc", |x, o| mov_cmem(x, o, Size::Word, true));
    t.on("11101111 MMMMMMMM xxxx01cc", |x, o| mov_cmem(x, o, Size::Word, false));
    t.on("11101111 MMMMMMMM xxxx10cc", |x, o| mov_cmem(x, o, Size::Long, true));
    t.on("11101111 MMMMMMMM xxxx11cc", |x, o| mov_cmem(x, o, Size::Long, false));
    t.on("10110110 MMMMMMMM", delay);
    t.on("0101111E 00zzzzzz", swap);
}

/// `MOV K8, Smem` (sign-extended to 16 bits) and `MOV K16, Smem` (p. 5-271).
fn mov_k_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = o.fs(b'K') as u16;
    let ea = ea::smem(x, o)?;
    x.write16(ea, v)
}

/// Writes a 16-bit value to a generic register: an accumulator through the dedicated load path, extended by SXMD
/// (SPRU374G p. 5-255).
fn load_reg<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, r: Reg, v: u16) {
    match r {
        Reg::Ac(n) => {
            let e = d::extend16(x, v);
            d::acc_set(x, n, e);
        }
        Reg::T(n) => x.set_t(n, v),
        Reg::Ar(n) => set_ar(x, n, v),
    }
}

/// `MOV Smem, dst`.
fn mov_smem_dst<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = x.read16(ea)?;
    load_reg(x, Reg::of(o.f(b'D')), v);
    Ok(())
}

/// `MOV [uns(]high_byte(Smem)[)], dst` / `low_byte` (pp. 5-256, 5-258): into an accumulator zero-extended with `uns`,
/// else extended by SXMD; into a T or AR register zero-extended with `uns`, else sign-extended whatever SXMD.
fn mov_byte_dst<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, half: Half) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let b = ea::read_byte(x, ea, half)?;
    let uns = o.f(b'u') == 1;
    match Reg::of(o.f(b'D')) {
        Reg::Ac(n) => {
            let v = if uns || !x.mode(Mode::Sxmd) {
                u64::from(b)
            } else {
                (i64::from(b as i8) as u64) & AC_MASK
            };
            d::acc_set(x, n, v);
        }
        r => {
            let v = if uns { u16::from(b) } else { i16::from(b as i8) as u16 };
            load_reg(x, r, v);
        }
    }
    Ok(())
}

/// `MOV src, Smem`: a T or AR register, or an accumulator's bits 15–0. The source is read after the operand's address
/// is formed: the address phase reads and modifies the address registers, and the execute phase reads the others
/// (SPRU371F Figure 1-7) \[C:doc\]. So `MOV AR1, *AR1+` stores AR1 + 1, as every register store here does.
fn mov_src_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = x.r().reg16(Reg::of(o.f(b'S')));
    x.write16(ea, v)
}

/// `MOV src, high_byte(Smem)` / `low_byte` (pp. 5-313, 5-314): the source's bits 7–0 to that byte, the other kept;
/// the source is read after the address phase ([`mov_src_smem`]).
fn mov_src_byte<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, half: Half) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = x.r().reg16(Reg::of(o.f(b'S'))) as u8;
    ea::write_byte(x, ea, half, v)
}

/// `MOV k4, dst` (zero-extended) and `MOV -k4, dst` (its two's complement, sign-extended to 40 bits in an
/// accumulator), SPRU374G pp. 5-261, 5-262.
fn mov_imm_dst<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, v: i64) -> Result<(), Stop> {
    match Reg::of(o.f(b'D')) {
        Reg::Ac(n) => d::acc_set(x, n, v as u64),
        Reg::T(n) => x.set_t(n, v as u16),
        Reg::Ar(n) => set_ar(x, n, v as u16),
    }
    Ok(())
}

/// `MOV K16, dst`: into an accumulator sign-extended by SXMD (p. 5-263).
fn mov_k16_dst<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    load_reg(x, Reg::of(o.f(b'D')), o.f(b'K') as u16);
    Ok(())
}

/// `MOV src, dst` (p. 5-273): into an accumulator a 40-bit move in the D-unit ALU (overflow by M40, saturation by
/// SATD; a T or AR source extended by SXMD); into a T or AR register the source's 16 low bits.
fn mov_src_dst<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (s, dst) = (Reg::of(o.f(b'S')), Reg::of(o.f(b'D')));
    match dst {
        Reg::Ac(n) => {
            let v = match s {
                Reg::Ac(m) => x.r().ac(m),
                _ => d::extend16(x, x.r().reg16(s)),
            };
            let m40 = x.mode(Mode::M40);
            d::acc_move(x, n, v, m40);
        }
        _ => {
            let v = x.r().reg16(s);
            load_reg(x, dst, v);
        }
    }
    Ok(())
}

/// The pair `pair(TAx)` names: TAx and TA(x + 1), x one of AR0, AR2, AR4, AR6, T0, T2 (pp. 5-264, 5-315).
fn pair(code: u32) -> Result<(Ta, Ta), Stop> {
    match ta(code)? {
        Ta::T(n) if n % 2 == 0 => Ok((Ta::T(n), Ta::T(n + 1))),
        Ta::Ar(n) if n % 2 == 0 => Ok((Ta::Ar(n), Ta::Ar(n + 1))),
        _ => Err(Stop::Invalid("pair() of an odd register")),
    }
}

/// `MOV dbl(Lmem), pair(TAx)` (p. 5-264): the high word to TAx, the low to TA(x + 1).
fn mov_dbl_pair<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (hi, lo) = pair(o.f(b'D'))?;
    let ea = ea::lmem(x, o)?;
    let v = x.read32(ea)?;
    ta_set(x, hi, (v >> 16) as u16);
    ta_set(x, lo, v as u16);
    Ok(())
}

/// `MOV pair(TAx), dbl(Lmem)` (p. 5-315): TAx to the high word, TA(x + 1) to the low, read after the address phase
/// ([`mov_src_smem`]).
fn mov_pair_dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (hi, lo) = pair(o.f(b'S'))?;
    let ea = ea::lmem(x, o)?;
    let v = u32::from(ta_get(x.r(), hi)) << 16 | u32::from(ta_get(x.r(), lo));
    x.write32(ea, v)
}

/// `MOV Xmem, Ymem` (p. 5-287).
fn mov_x_y<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (ex, ey) = ea::dual(x, o, Size::Word, ea::dual_kind(o.row))?;
    let v = x.read16(ex)?;
    x.write16(ey, v)
}

/// `MOV dbl(Xmem), dbl(Ymem)` (p. 5-286).
fn mov_dbl_x_y<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (ex, ey) = ea::dual(x, o, Size::Long, ea::dual_kind(o.row))?;
    let v = x.read32(ex)?;
    x.write32(ey, v)
}

/// `MOV Cmem, Smem`, `MOV Smem, Cmem`, `MOV Cmem, dbl(Lmem)`, `MOV dbl(Lmem), Cmem` (pp. 5-282 to 5-285): the
/// coefficient not on the B bus (the MMRs in reach).
fn mov_cmem<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    size: Size,
    from_cmem: bool,
) -> Result<(), Stop> {
    let (es, ec) = ea::smem_cmem(x, o, size, size, false)?;
    let (from, to) = if from_cmem { (ec, es) } else { (es, ec) };
    match size {
        Size::Word => {
            let v = x.read16(from)?;
            x.write16(to, v)
        }
        Size::Long => {
            let v = x.read32(from)?;
            x.write32(to, v)
        }
    }
}

/// `DELAY Smem` (p. 5-150): the word copied to the next address; no I/O access (BERRINT, SPRU371F Table 6-25).
fn delay<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (ea, next) = ea::smem_and_next(x, o)?;
    if matches!(ea, Ea::Io(_)) {
        return x.refuse(ea, true);
    }
    let v = x.read16(ea)?;
    x.write16(next, v)
}

/// The register pairs a swap code exchanges (SPRU374G Table 6-2's `SWAP` codes, pp. 5-493 to 5-503) \[C:doc\]; `None`
/// for a reserved code. The translator shares it ([`crate::xlat::swaps`]).
#[must_use]
pub(crate) const fn swaps(code: u32) -> Option<&'static [(Reg, Reg)]> {
    use Reg::{Ac, Ar, T};
    Some(match code & 0x3F {
        0x00 => &[(Ac(0), Ac(2))],
        0x01 => &[(Ac(1), Ac(3))],
        0x04 => &[(T(0), T(2))],
        0x05 => &[(T(1), T(3))],
        0x08 => &[(Ar(0), Ar(2))],
        0x09 => &[(Ar(1), Ar(3))],
        0x0C => &[(Ar(4), T(0))],
        0x0D => &[(Ar(5), T(1))],
        0x0E => &[(Ar(6), T(2))],
        0x0F => &[(Ar(7), T(3))],
        0x10 => &[(Ac(0), Ac(2)), (Ac(1), Ac(3))],
        0x14 => &[(T(0), T(2)), (T(1), T(3))],
        0x18 => &[(Ar(0), Ar(2)), (Ar(1), Ar(3))],
        0x1C => &[(Ar(4), T(0)), (Ar(5), T(1))],
        0x1E => &[(Ar(6), T(2)), (Ar(7), T(3))],
        0x2C => &[(Ar(4), T(0)), (Ar(5), T(1)), (Ar(6), T(2)), (Ar(7), T(3))],
        0x38 => &[(Ar(0), Ar(1))],
        _ => return None,
    })
}

fn swap_get(r: Seen<'_>, s: Reg) -> u64 {
    match s {
        Reg::Ac(n) => r.ac(n),
        Reg::T(n) => u64::from(r.t(n)),
        Reg::Ar(n) => u64::from(r.ar(n)),
    }
}

fn swap_set<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, s: Reg, v: u64) {
    match s {
        Reg::Ac(n) => d::acc_set(x, n, v),
        Reg::T(n) => x.set_t(n, v as u16),
        Reg::Ar(n) => set_ar(x, n, v as u16),
    }
}

/// `SWAP`, `SWAPP`, `SWAP4`: parallel exchanges on a dedicated datapath, no flag affected; a reserved code stops.
fn swap<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let Some(pairs) = swaps(o.f(b'z')) else {
        return Err(Stop::Invalid("a reserved swap code"));
    };
    for &(a, b) in pairs {
        let (va, vb) = (swap_get(x.r(), a), swap_get(x.r(), b));
        swap_set(x, a, vb);
        swap_set(x, b, va);
    }
    Ok(())
}
