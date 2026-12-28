// SPDX-License-Identifier: MPL-2.0

//! The generators: random machine states (edge-biased registers, canonical status words), memories with edge values
//! where the pointers point, single instructions by row, and short programs with nested repeats, pairs, calls,
//! execute-conditionally and an interrupt service routine.

use alloc::vec::Vec;

use crate::decode::{
    Decoder, EXTENDED_REGISTER_ROWS, QUALIFIER_ROWS, SOFT_DUAL_FLOW, SOFT_DUAL_MAR_EXCLUDED, SOFT_DUAL_MEM_EXCLUDED,
    SoftForm, XCC_PAIRED_ROWS, names_extended_register, soft_dual_mar_row,
};
use crate::diff::rng::Rng;
use crate::encode::{self, encode};
use crate::model::machine::{not_repeatable, uses_stack};
use crate::model::sem;
use crate::model::status::{self, Flag, set_flag};
use crate::pattern::smem_ext_len;
use crate::shared::{MachineState, Memory, PageModel, RawDecode, RowId, Sym};
use crate::table::ROWS;

/// Where the programs live (byte addresses): the main code, the subroutine, the interrupt service routine; the
/// vector pointers (IVPD = IVPH, so the table is at byte `VEC_PTR << 8`).
pub const CODE: u32 = 0x00_8000;
/// The subroutine's address.
pub const SUB: u32 = 0x00_A000;
/// The interrupt service routine's address.
pub const ISR: u32 = 0x00_C000;
/// IVPD and IVPH in the programs.
pub const VEC_PTR: u16 = 0x0100;
/// The data stack and the system stack in the programs (data words, page 0: clear of the code bytes).
pub const STACKS: (u16, u16) = (0x3000, 0x3800);

/// `nop` (row 55, `0010000E`), its enable bit clear.
pub const NOP: u8 = 0x20;

/// Loop-context values that CFCT may hold (SPRU371F Table 2-11's codes, with the single-repeat bits).
const LOOP_CODES: [u8; 8] = [0x00, 0x02, 0x03, 0x07, 0x08, 0x09, 0x80, 0xC2];

/// The addressing bytes with an extension or a special meaning (Table 6-2 p. 6-16): `*abs16(#k16)`, `*(#k23)`,
/// `*port(#k16)`, the CDP forms.
const SPECIAL_SMEM: [u32; 8] = [0x11, 0x31, 0x51, 0x71, 0x91, 0xB1, 0xD1, 0xF1];

/// A random state for `model` with PC at `pc`: registers edge-biased, status words canonical (their read-fixed bits
/// at their fixed values, ST0's DP field equal to DP 15-7), the unused page-model fields 0, no loop, no pending
/// execute-conditionally, the stack gate open.
#[must_use]
pub fn state(rng: &mut Rng, model: PageModel, pc: u32) -> MachineState {
    let mut st = MachineState::default();
    for i in 0..4 {
        st.ac[i] = rng.ac_edge();
        st.t[i] = rng.u16_edge();
    }
    for i in 0..8 {
        st.ar[i] = pointer(rng);
    }
    st.cdp = pointer(rng);
    st.dp = rng.u16_edge();
    st.sp = rng.u16_edge();
    st.ssp = rng.u16_edge();
    st.pdp = rng.bits(9) as u16;
    for i in 0..3 {
        st.bk[i] = buffer_size(rng);
    }
    for i in 0..5 {
        st.bsa[i] = if rng.chance(3, 4) {
            rng.bits(12) as u16
        } else {
            rng.u16_edge()
        };
    }
    st.trn = [rng.u16_edge(), rng.u16_edge()];
    st.brc0 = rng.u16_edge();
    st.brc1 = rng.u16_edge();
    st.brs1 = rng.u16_edge();
    st.rsa = [rng.bits(24) as u32, rng.bits(24) as u32];
    st.rea = [rng.bits(24) as u32, rng.bits(24) as u32];
    st.rptc = rng.u16_edge();
    st.csr = rng.u16_edge();
    for n in 0..4 {
        st.st[n] = rng.u16_edge() ^ rng.bits(16) as u16;
    }
    st.ier = [rng.bits(16) as u16 & 0xFFFC, rng.bits(11) as u16];
    st.ifr = [rng.bits(16) as u16 & 0xFFFC, rng.bits(11) as u16];
    st.dbier = [rng.bits(16) as u16 & 0xFFFC, rng.bits(11) as u16];
    st.ivpd = rng.bits(16) as u16;
    st.ivph = rng.bits(16) as u16;
    st.pc = pc & 0xFF_FFFF;
    st.reta = rng.bits(24) as u32;
    st.cfct = rng.pick(&LOOP_CODES);
    st.dbstat = rng.bits(16) as u16;
    st.stack_mode = rng.below(3) as u8;
    st.mmr_latch = rng.bits(16) as u16;
    st.xpc = rng.bits(8) as u8;
    match model {
        PageModel::Rev2 => {
            for i in 0..8 {
                st.arh[i] = rng.bits(7) as u8;
            }
            st.cdph = rng.bits(7) as u8;
            st.dph = rng.bits(7) as u8;
            st.sph = rng.bits(7) as u8;
        }
        PageModel::Lead3Mdp => {
            st.dph = rng.bits(7) as u8;
            st.mdp05 = rng.bits(7) as u8;
            st.mdp67 = rng.bits(7) as u8;
        }
    }
    canonical(model, &mut st);
    st
}

/// Makes a state canonical: the status words' read-fixed bits, ST0's DP field from DP, the Lead3 bridge mirror, and
/// CACLR clear -- both machines complete the cache flush at once \[S\], so no reachable state holds CACLR = 1 (an
/// unreachable CACLR = 1 would make the two differ on when it clears, the core on any ST3 write, this reference on a
/// whole-register write).
pub fn canonical(model: PageModel, st: &mut MachineState) {
    for n in 0..4 {
        let (m, v) = status::fixed_read(model, n);
        st.st[n] = (st.st[n] & !m) | v;
    }
    if let Some((r, b)) = status::place(model, Flag::Caclr) {
        st.st[r] &= !(1 << b);
    }
    st.st[0] = (st.st[0] & !status::DP_FIELD) | (st.dp >> 7);
    if model == PageModel::Lead3Mdp {
        st.idle_ack = (st.st[3] & 0x3) as u8;
    }
}

/// A pointer: mostly anywhere, sometimes in the MMR block, sometimes at a page edge.
fn pointer(rng: &mut Rng) -> u16 {
    match rng.below(20) {
        0 => rng.below(0x60) as u16,
        1 => rng.pick(&[0x0060, 0x00FF, 0xFFFF, 0x7FFF, 0x8000]),
        _ => rng.bits(16) as u16,
    }
}

/// A circular buffer size: mostly small, sometimes 0 (a stop when used) or large.
fn buffer_size(rng: &mut Rng) -> u16 {
    match rng.below(8) {
        0 => 0,
        1 => rng.u16_edge(),
        _ => 1 + rng.below(16) as u16,
    }
}

/// The 7-bit page an address register (0..=7, 8 = CDP) addresses under `model`.
#[must_use]
pub fn page_of(model: PageModel, st: &MachineState, n: usize) -> u32 {
    u32::from(
        match (model, n) {
            (PageModel::Rev2, 8) => st.cdph,
            (PageModel::Rev2, _) => st.arh[n],
            (PageModel::Lead3Mdp, 8) => st.dph,
            (PageModel::Lead3Mdp, 0..=5) => st.mdp05,
            (PageModel::Lead3Mdp, _) => st.mdp67,
        } & 0x7F,
    )
}

/// A memory over a random background, with edge values written around every pointer, the DP window's first words
/// and the stack tops (so that operands often hit an edge).
#[must_use]
pub fn memory(rng: &mut Rng, model: PageModel, st: &MachineState) -> Memory {
    let mut m = Memory::new(rng.next_u64());
    let mut bases: Vec<u32> = (0..9)
        .map(|n| {
            let p = if n == 8 { st.cdp } else { st.ar[n] };
            page_of(model, st, n) << 16 | u32::from(p)
        })
        .collect();
    bases.push(u32::from(st.dph & 0x7F) << 16 | u32::from(st.dp));
    let stack_page = if model == PageModel::Rev2 {
        u32::from(st.sph & 0x7F) << 16
    } else {
        0
    };
    bases.push(stack_page | u32::from(st.sp));
    bases.push(stack_page | u32::from(st.ssp));
    for b in bases {
        if rng.chance(1, 2) {
            for d in 0..4 {
                m.set_data((b + d) & 0x7F_FFFF, rng.u16_edge());
            }
        }
    }
    m
}

/// An addressing byte: DP/SP-direct, AR-indirect (every modifier) or one of the special forms.
pub fn smem_byte(rng: &mut Rng) -> u32 {
    match rng.below(20) {
        0..=5 => (rng.bits(7) as u32) << 1,
        6..=16 => loop {
            let a = (rng.bits(7) as u32) << 1 | 1;
            // b4 = 1 with MMM = 000 is a special form, drawn below
            if a & 0x1E != 0x10 {
                break a;
            }
        },
        _ => rng.pick(&SPECIAL_SMEM),
    }
}

/// The extension value for addressing byte `a` (`n` bytes): an absolute address, an I/O address or a small signed
/// offset (the K16 forms).
fn ext_value(rng: &mut Rng, a: u32, n: u8) -> u32 {
    if n == 3 {
        return rng.bits(23) as u32;
    }
    let k16_offset = matches!(a, 0xD1 | 0xF1) || (a & 1 == 1 && a & 0x1E == 0x0C) || (a & 1 == 1 && a & 0x1E == 0x0E);
    if k16_offset && rng.chance(3, 4) {
        (rng.below(33) as i32 - 16) as u32 & 0xFFFF
    } else {
        u32::from(rng.u16_edge())
    }
}

/// Row `row`'s bytes with random fields (the enable bit `e`, the addressing byte by [`smem_byte`], the extension).
#[must_use]
pub fn insn(rng: &mut Rng, dec: &Decoder, row: u16, e: u32) -> Vec<u8> {
    insn_with(rng, dec, row, e, smem_byte)
}

/// As [`insn`] with the addressing byte drawn by `smem`.
pub fn insn_with(rng: &mut Rng, dec: &Decoder, row: u16, e: u32, smem: fn(&mut Rng) -> u32) -> Vec<u8> {
    let vals = values(rng, dec, row, e, smem);
    encode(dec, row, &vals).unwrap_or_else(|e| panic!("row {row}: generated values do not encode: {e:?}"))
}

/// As [`insn_with`], drawn again (up to 16 times) while the fields fall in a combination the sources leave undefined
/// ([`sane`]): a program should run, not stop at its first instruction (public for the translator's synthetic mains).
#[must_use]
pub fn insn_sane(rng: &mut Rng, dec: &Decoder, row: u16, e: u32, smem: fn(&mut Rng) -> u32) -> Vec<u8> {
    let mut vals = values(rng, dec, row, e, smem);
    for _ in 0..16 {
        if sane(dec, row, &vals) {
            break;
        }
        vals = values(rng, dec, row, e, smem);
    }
    encode(dec, row, &vals).unwrap_or_else(|e| panic!("row {row}: generated values do not encode: {e:?}"))
}

/// Is a field combination free of the cases the reference stops on as undefined: a condition code Table 6-2
/// reserves, an accumulator where the syntax names an A-unit register (`TAx`), an odd or accumulator register in
/// `pair(TAx)`, AC1/AC3 in `pair(HI/LO(ACx))`, one accumulator for two results, a reserved swap code?
#[must_use]
pub fn sane(dec: &Decoder, row: u16, vals: &[u32]) -> bool {
    let l = dec.layout(row);
    // an adopted row has no such field but the tools' store its 23-bit register
    let syn = crate::table::row(row).map_or("", |r| r.syn);
    let (ta_only, xa_only) = (sem::ta_only(row), sem::xa_only(row));
    let mut acc_dst = Vec::new();
    let mut regs = Vec::new();
    for (f, v) in l.fields.iter().zip(vals) {
        match f.sym {
            Sym::Cond if matches!(v & 0x7F, 0x67 | 0x6C..=0x6F | 0x77) => return false,
            Sym::Fddd | Sym::Fsss => {
                if syn.contains("pair(TA") && !matches!(v, 4 | 6 | 8 | 10 | 12 | 14) {
                    return false;
                }
                if ta_only && *v < 4 {
                    return false;
                }
                regs.push(*v);
            }
            Sym::Xddd | Sym::Xsss if xa_only && *v < 4 => return false,
            Sym::AccDst | Sym::AccSrc if syn.contains("pair(HI(AC") || syn.contains("pair(LO(AC") => {
                if v & 1 == 1 {
                    return false;
                }
                if f.sym == Sym::AccDst {
                    acc_dst.push(*v);
                }
            }
            Sym::AccDst => acc_dst.push(*v),
            Sym::KUns if row == 132 && !sem::swap_code_defined(*v) => return false,
            _ => {}
        }
    }
    let two_results = acc_dst.len() == 2 && acc_dst[0] == acc_dst[1];
    let two_pops = row == 68 && regs.len() == 2 && regs[0] == regs[1];
    !(two_results || two_pops)
}

/// Random field values for row `row` (the enable bit `e`, the addressing byte by `smem`, then the extension).
fn values(rng: &mut Rng, dec: &Decoder, row: u16, e: u32, smem: fn(&mut Rng) -> u32) -> Vec<u32> {
    let l = dec.layout(row);
    let mut vals: Vec<u32> = Vec::with_capacity(l.fields.len() + 1);
    let mut ext = (0u32, 0u8);
    for f in &l.fields {
        let v = match f.sym {
            Sym::E => e,
            Sym::Smem => {
                let a = smem(rng);
                ext = (a, smem_ext_len(a as u8));
                a
            }
            _ => rng.field(f.width),
        };
        vals.push(v);
    }
    if ext.1 > 0 {
        vals.push(ext_value(rng, ext.0, ext.1));
    }
    vals
}

/// Whether the page model has row `row` as a member of its packets by the registers it names: a row of an extended
/// register is one in revision 2's reading alone (`R2-SOFT-DUAL`; the Lead3 has no such row, `L3-XAR`).
fn registers_fit(dec: &Decoder, row: u16) -> bool {
    dec.model() == PageModel::Rev2 || !names_extended_register(RowId(row))
}

/// The rows of `pool` with their operand byte second -- a soft-dual packet's possible members (`L3-SD-FAMILY`: the
/// rows of A0h..FFh, Table 6-1's and the adopted Lead3 ones).
fn operand_second(dec: &Decoder, pool: &[u16]) -> Vec<u16> {
    pool.iter()
        .copied()
        .filter(|r| dec.has_row(*r) && dec.layout(*r).smem().is_some_and(|f| f.pos == 8))
        .collect()
}

/// The rows of `pool` a soft-dual packet with a memory second takes as either member (`L3-SD-MEM`): an operand byte
/// second, and none of `L3-SD-UNDECIDED`'s refusals -- [`SOFT_DUAL_MEM_EXCLUDED`] (5), [`SOFT_DUAL_FLOW`] (7), under
/// the Lead3 the extended-register rows (3).
#[must_use]
pub fn soft_mem_rows(dec: &Decoder, pool: &[u16]) -> Vec<u16> {
    operand_second(dec, pool)
        .into_iter()
        .filter(|r| !SOFT_DUAL_MEM_EXCLUDED.contains(r) && registers_fit(dec, *r) && *r != SOFT_DUAL_FLOW)
        .collect()
}

/// The rows of `pool` a soft-dual packet with a MAR second takes as its first (`L3-SD-MAR`): an operand byte second,
/// at most three bytes (six with the MAR's three, SPRU375G §2.2), none of [`SOFT_DUAL_MAR_EXCLUDED`] (6),
/// [`SOFT_DUAL_FLOW`] (7) or, under the Lead3, the extended-register rows (3).
#[must_use]
pub fn soft_mar_firsts(dec: &Decoder, pool: &[u16]) -> Vec<u16> {
    operand_second(dec, pool)
        .into_iter()
        .filter(|r| {
            dec.layout(*r).len <= 3
                && !SOFT_DUAL_MAR_EXCLUDED.contains(r)
                && registers_fit(dec, *r)
                && *r != SOFT_DUAL_FLOW
        })
        .collect()
}

/// How [`soft_dual`] draws a packet.
#[derive(Clone, Copy, Debug)]
pub struct SoftDraw {
    /// A program's packet, which should run: each member's fields drawn again while they fall in a combination the
    /// reference stops on ([`sane`]); at most one member of a D-unit class and no register both members name as a
    /// destination (a coarse stand-in for SPRU375G §2.2's one write a phase, as the pair generator's); a MAR's constant
    /// below 8, which the programs' circular buffers take; the Xmem and the Ymem on two auxiliary registers but in one
    /// packet of six, where they share one register and one modifier (`L3-DUAL-ONE-MOD`'s single move). Otherwise the
    /// fields are the edge-biased draws of [`insn_with`] (but a MAR's TAx fields three times in four [`sane`]), and a
    /// packet in four puts both operands on one register (half of those with two modifiers, which stop).
    pub sane: bool,
    /// A MAR second's first's operand byte (drawn again while it asks for an extension, which the form refuses).
    pub smem: fn(&mut Rng) -> u32,
}

/// The raw draws of the drivers the decode differential, the row differential and the mode matrices: edge-biased
/// fields, any operand byte [`smem_byte`] draws.
pub const RAW_DRAW: SoftDraw = SoftDraw {
    sane: false,
    smem: smem_byte,
};

/// The draws of a program's packets (the program differential) and of the pair differential's: packets that should run,
/// a MAR second's first with an operand byte as a program's instructions take one.
pub const PROGRAM_DRAW: SoftDraw = SoftDraw {
    sane: true,
    smem: program_smem,
};

/// Does `bytes` (one instruction as revision 2 writes it) decode to `row`? (A member drawn where Table 6-1's two
/// overlapping pairs meet decodes to the extended-register row, which is not the row drawn and under the Lead3 none.)
fn decodes_as(dec: &Decoder, bytes: &[u8], row: u16) -> bool {
    matches!(dec.decode(bytes), RawDecode::Insn(i) if i.row.0 == row && usize::from(i.len) == bytes.len())
}

/// The registers an instruction's destination fields name (`FDDD`, `DD`, `dd`, `XDDD`: an extended register by its low
/// word), by what they are.
fn destinations(dec: &Decoder, bytes: &[u8]) -> Vec<crate::model::regs::Reg> {
    use crate::model::regs::{Reg, XReg, fcode, xcode};
    let RawDecode::Insn(i) = dec.decode(bytes) else {
        return Vec::new();
    };
    i.fields
        .as_slice()
        .iter()
        .filter_map(|(s, v)| match s {
            Sym::Fddd => Some(fcode(*v)),
            Sym::AccDst => Some(Reg::Ac(*v as u8)),
            Sym::TDst => Some(Reg::T(*v as u8)),
            Sym::Xddd => Some(match xcode(*v) {
                XReg::Ac(n) => Reg::Ac(n),
                XReg::Xsp => Reg::Sp,
                XReg::Xssp => Reg::Ssp,
                XReg::Xdp => Reg::Dp,
                XReg::Xcdp => Reg::Cdp,
                XReg::Xar(n) => Reg::Ar(n),
            }),
            _ => None,
        })
        .collect()
}

/// One member's bytes as revision 2 writes it, its operand byte by `smem`, redrawn (up to 64 times) until it decodes
/// to its row with no extension.
fn soft_member(rng: &mut Rng, dec: &Decoder, row: u16, smem: fn(&mut Rng) -> u32, sane: bool) -> Option<Vec<u8>> {
    for _ in 0..64 {
        let b = if sane {
            insn_sane(rng, dec, row, 0, smem)
        } else {
            insn_with(rng, dec, row, 0, smem)
        };
        if b.len() == usize::from(dec.layout(row).len) && decodes_as(dec, &b, row) {
            return Some(b);
        }
    }
    None
}

/// A random soft-dual packet of `form` that the decoder takes, its members drawn from `members` ([`soft_mem_rows`]
/// for a memory second, [`soft_mar_firsts`] for a MAR second's first; the MAR row is one of the twelve `mar()` rows
/// with its code, [`soft_dual_mar_row`]) and laid out by [`encode::soft_dual`].
///
/// # Panics
/// When `members` is empty or offers no member that decodes.
#[must_use]
pub fn soft_dual(rng: &mut Rng, dec: &Decoder, form: SoftForm, members: &[u16], draw: SoftDraw) -> Vec<u8> {
    assert!(!members.is_empty(), "no soft-dual members to draw from");
    for _ in 0..256 {
        let a = rng.pick(members);
        match form {
            SoftForm::Mem => {
                let room = 6 - dec.layout(a).len;
                let seconds: Vec<u16> = members.iter().copied().filter(|r| dec.layout(*r).len <= room).collect();
                if seconds.is_empty() {
                    continue;
                }
                let b = rng.pick(&seconds);
                let d_unit = |r: u16| matches!(sem::class(r), "arith" | "logic" | "mac");
                if draw.sane && d_unit(a) && d_unit(b) {
                    continue;
                }
                let (Some(x), Some(y)) = (
                    soft_member(rng, dec, a, |_| 0x01, draw.sane),
                    soft_member(rng, dec, b, |_| 0x01, draw.sane),
                ) else {
                    continue;
                };
                if draw.sane && destinations(dec, &x).iter().any(|r| destinations(dec, &y).contains(r)) {
                    continue;
                }
                let (xa, xm) = (rng.below(8) as u8, rng.below(8) as u8);
                let (ya, ym) = if draw.sane {
                    if rng.chance(1, 6) {
                        (xa, xm)
                    } else {
                        ((xa + 1 + rng.below(7) as u8) & 7, rng.below(8) as u8)
                    }
                } else if rng.chance(1, 4) {
                    (xa, if rng.chance(1, 2) { xm } else { rng.below(8) as u8 })
                } else {
                    (rng.below(8) as u8, rng.below(8) as u8)
                };
                return encode::soft_dual(&x, &y, Some(((xa, xm), (ya, ym))));
            }
            SoftForm::Mar => {
                let Some(x) = soft_member(rng, dec, a, draw.smem, draw.sane) else {
                    continue;
                };
                let code = loop {
                    let c = rng.below(16) as u8;
                    if soft_dual_mar_row(c).is_some() {
                        break c;
                    }
                };
                let Some(mar) = soft_dual_mar_row(code) else { continue };
                // an accumulator code in a `mar()` row's TAx fields stops (the syntax names TAx; the builds' MAR
                // seconds never hold one, `L3-SD-MAR`): the raw draws keep one in four of them
                let mut m = if draw.sane || rng.chance(3, 4) {
                    insn_sane(rng, dec, mar, 0, smem_byte)
                } else {
                    insn_with(rng, dec, mar, 0, smem_byte)
                };
                if draw.sane && code & 4 != 0 {
                    m[1] = rng.below(8) as u8;
                }
                return encode::soft_dual(&x, &m, None);
            }
        }
    }
    panic!("no soft-dual packet of {form:?} from {} members", members.len());
}

/// Random soft-dual bytes of `form`'s shape that the delta register mostly refuses (`L3-SD-UNDECIDED`, `L3-SD-88`) --
/// for the decode differential, whose two decoders must refuse alike: any member with its operand byte second (the
/// excluded rows, the extended-register rows, `if (ARn_mod != #0) goto`, any length), any opcode byte of A0h..FFh for a
/// first (the unassigned ones among them), any MAR code, any operand byte under a MAR second (the extension forms among
/// them); then, one time in four, a byte 3 drawn at random or a head of 0x88/0x89.
#[must_use]
pub fn soft_dual_any(rng: &mut Rng, dec: &Decoder, form: SoftForm, pool: &[u16]) -> Vec<u8> {
    let all = operand_second(dec, pool);
    let smem: fn(&mut Rng) -> u32 = match form {
        SoftForm::Mem => |_| 0x01,
        SoftForm::Mar => smem_byte,
    };
    let pick = |rng: &mut Rng| -> Vec<u8> {
        let r = rng.pick(&all);
        let mut b = insn_with(rng, dec, r, 0, smem);
        if rng.chance(1, 8) {
            b[0] = 0xA0 + rng.below(0x60) as u8;
        }
        b
    };
    let x = pick(rng);
    let mut out = match form {
        SoftForm::Mem => {
            let y = pick(rng);
            let xy = (
                (rng.below(8) as u8, rng.below(8) as u8),
                (rng.below(8) as u8, rng.below(8) as u8),
            );
            encode::soft_dual(&x, &y, Some(xy))
        }
        SoftForm::Mar => {
            let m = [0x14, rng.bits(8) as u8, rng.bits(8) as u8];
            encode::soft_dual(&x, &m, None)
        }
    };
    match rng.below(8) {
        0 => out[3] = rng.bits(8) as u8,
        1 => out[0] = 0x88 | rng.below(2) as u8,
        _ => {}
    }
    out
}

/// The rows the pair differential pairs: every row but the control flow, the qualifiers, the paired
/// execute-conditionally and, under the Lead3, the extended-register rows -- a pair at one boundary needs no program
/// around it, so the loop registers', the stack pointers' and the status bits' loads, which [`plain_rows`] keeps out of
/// programs, pair too.
#[must_use]
pub fn pairable_rows(model: PageModel) -> Vec<u16> {
    ROWS.iter()
        .map(|r| r.id)
        .filter(|r| {
            let delta = model == PageModel::Lead3Mdp && EXTENDED_REGISTER_ROWS.contains(r);
            !(sem::is_control(*r) || delta || QUALIFIER_ROWS.contains(r) || XCC_PAIRED_ROWS.contains(r))
        })
        .collect()
}

/// A state between `a` and `b` for the pair differential: each register -- an array one element at a time -- `a`'s or
/// `b`'s at random, the rest (the pc, the hidden state) `b`'s, made canonical. Run again from it, a pair's writes
/// change some registers and repeat the values of others.
#[must_use]
pub fn mix(rng: &mut Rng, model: PageModel, a: &MachineState, b: &MachineState) -> MachineState {
    let mut m = b.clone();
    macro_rules! pick {
        ($($f:ident),*) => {
            $(if rng.chance(1, 2) { m.$f = a.$f; })*
        };
    }
    macro_rules! pick_each {
        ($($f:ident),*) => {
            $(for i in 0..m.$f.len() { if rng.chance(1, 2) { m.$f[i] = a.$f[i]; } })*
        };
    }
    pick_each!(ac, t, ar, arh, bk, bsa, trn, rsa, rea, st);
    pick!(
        cdp, cdph, dp, dph, mdp05, mdp67, sp, ssp, sph, pdp, brc0, brc1, brs1, rptc, csr
    );
    canonical(model, &mut m);
    m
}

/// A parallel pair for the pair differential: row `a`, then row `b` with its parallel-enable bit set, each drawn with
/// sane fields (addressing bytes as a program draws them); `same` pairs `a` with itself -- `b` must be `a` -- with the
/// very fields of the first. `None` when the draw makes no pair: longer than six bytes, or with an addressing extension
/// (SPRU375G §2.2).
#[must_use]
pub fn pair_of(rng: &mut Rng, dec: &Decoder, a: u16, b: u16, same: bool) -> Option<Vec<u8>> {
    let draw = |rng: &mut Rng, row: u16, e: u32| {
        let mut v = values(rng, dec, row, e, program_smem);
        for _ in 0..16 {
            if sane(dec, row, &v) {
                break;
            }
            v = values(rng, dec, row, e, program_smem);
        }
        v
    };
    let va = draw(rng, a, 0);
    let vb = if same {
        let l = dec.layout(a);
        let mut v = va.clone();
        let i = l.fields.iter().position(|f| f.sym == Sym::E)?;
        v[i] = 1;
        v
    } else {
        draw(rng, b, 1)
    };
    let x = encode(dec, a, &va).ok()?;
    let y = encode(dec, b, &vb).ok()?;
    let plain = |r: u16, bytes: &Vec<u8>| usize::from(dec.layout(r).len) == bytes.len();
    (x.len() + y.len() <= 6 && plain(a, &x) && plain(b, &y)).then(|| [x, y].concat())
}

/// Rows a program may use as plain instructions: no control flow, no qualifier, no stack-pointer or loop-register
/// load, no status-bit instruction (C54CM must not change inside a loop, SPRU375G p. 5-346), no delta row.
#[must_use]
pub fn plain_rows(model: PageModel) -> Vec<u16> {
    ROWS.iter()
        .map(|r| r.id)
        .filter(|r| {
            let ctl = sem::is_control(*r);
            let loop_regs = matches!(r, 47..=49 | 112..=114 | 274..=276);
            let sp = matches!(r, 99 | 109 | 110 | 152 | 159 | 267 | 268);
            let status = matches!(r, 82..=89);
            let delta = model == PageModel::Lead3Mdp && EXTENDED_REGISTER_ROWS.contains(r);
            !(ctl || loop_regs || sp || status || delta || QUALIFIER_ROWS.contains(r) || XCC_PAIRED_ROWS.contains(r))
        })
        .collect()
}

/// The addressing byte a program draws: page-1 pointers only (the program's data), no absolute form that could
/// reach the code, the stacks or the vectors.
fn program_smem(rng: &mut Rng) -> u32 {
    match rng.below(10) {
        0..=2 => (rng.bits(7) as u32) << 1,
        _ => loop {
            let a = (rng.bits(7) as u32) << 1 | 1;
            if a & 0x1E != 0x10 && a & 0x1E != 0x0C && a & 0x1E != 0x0E {
                break a;
            }
        },
    }
}

/// An AR-indirect addressing byte with no extension.
fn indirect_smem(rng: &mut Rng) -> u32 {
    loop {
        let a = (rng.bits(7) as u32) << 1 | 1;
        if a & 0x1E != 0x10 && a & 0x1E != 0x0C && a & 0x1E != 0x0E {
            return a;
        }
    }
}

/// A short program: the main code (at [`CODE`], ending in a branch to itself), a subroutine (at [`SUB`]) and an
/// interrupt service routine (at [`ISR`]).
#[derive(Clone, Debug, Default)]
pub struct Program {
    /// The main code.
    pub main: Vec<u8>,
    /// The subroutine, ending in `return`.
    pub sub: Vec<u8>,
    /// The interrupt service routine, ending in `return_int`.
    pub isr: Vec<u8>,
}

/// The program generator's state.
struct Gen<'a> {
    rng: &'a mut Rng,
    dec: &'a Decoder,
    plain: &'a [u16],
    repeatable: &'a [u16],
    paired: &'a [u16],
    /// The plain rows that leave the stack alone (the subroutine's and the service routine's bodies).
    quiet: &'a [u16],
    /// The plain rows a soft-dual packet takes: as either member with a memory second ([`soft_mem_rows`]), as the
    /// first with a MAR second ([`soft_mar_firsts`]).
    soft: (&'a [u16], &'a [u16]),
    nest: bool,
    /// Soft-dual pairs among the items whatever the decode knob says ([`Shape::soft_dual`]).
    soft_forced: bool,
    /// Critical sections among the items ([`Shape::intm_sections`]).
    sections: bool,
    /// The translator's bundle kinds among the items ([`Shape::coverage`]).
    coverage: bool,
    /// The other paired execute-conditionally head among the items ([`Shape::xcc_after`]).
    xcc_after: bool,
}

impl Gen<'_> {
    fn enc(&self, row: u16, vals: &[u32]) -> Vec<u8> {
        encode(self.dec, row, vals).unwrap_or_else(|e| panic!("row {row}: {e:?}"))
    }

    /// A condition code Table 6-2 defines.
    fn cond(&mut self) -> u32 {
        loop {
            let c = self.rng.bits(7) as u32;
            if !matches!(c, 0x67 | 0x6C..=0x6F | 0x77) {
                return c;
            }
        }
    }

    fn plain(&mut self) -> Vec<u8> {
        let r = self.rng.pick(self.plain);
        insn_sane(self.rng, self.dec, r, 0, program_smem)
    }

    /// A plain instruction that leaves the stack alone: no push or pop, and AR-indirect operands only (with CPL = 1
    /// a direct operand is SP-relative and could overwrite the return address).
    fn quiet(&mut self) -> Vec<u8> {
        let r = self.rng.pick(self.quiet);
        insn_sane(self.rng, self.dec, r, 0, indirect_smem)
    }

    /// The auxiliary register an instruction's addressing byte modifies, if it is AR-indirect.
    fn smem_ar(&self, row: u16, bytes: &[u8]) -> Option<u8> {
        let l = self.dec.layout(row);
        let f = l.smem()?;
        let w = crate::decode::be(&bytes[..usize::from(l.len)]);
        let a = crate::decode::field_value(w, l.len, f.pos, f.width);
        (a & 1 == 1 && a & 0x1E != 0x10).then_some((a >> 5) as u8)
    }

    /// Two instructions under one enable bit, the pair no longer than 6 bytes and without an extension (SPRU375G
    /// §2.2); the second member has an enable bit; the two do not modify one auxiliary register (a register written
    /// twice in one phase, which stops). One member is a D-unit instruction (`arith`, `logic`, `mac`) and the other a
    /// `mov`: a coarse stand-in for §2.3's operator conflicts (two D-unit ALU instructions may not pair), whose full
    /// table (Table 4-1) this reference does not carry.
    fn pair(&mut self) -> Vec<u8> {
        let d_unit = |r: u16| matches!(sem::class(r), "arith" | "logic" | "mac");
        for _ in 0..32 {
            let a = self.rng.pick(self.plain);
            let b = self.rng.pick(self.paired);
            if d_unit(a) == d_unit(b) || (sem::class(a) != "mov" && sem::class(b) != "mov") {
                continue;
            }
            let x = insn_sane(self.rng, self.dec, a, 0, program_smem);
            let y = insn_sane(self.rng, self.dec, b, 1, program_smem);
            let plain_len = |r: u16, v: &Vec<u8>| usize::from(self.dec.layout(r).len) == v.len();
            let shared_ar = matches!((self.smem_ar(a, &x), self.smem_ar(b, &y)), (Some(p), Some(q)) if p == q);
            if x.len() + y.len() <= 6 && plain_len(a, &x) && plain_len(b, &y) && !shared_ar {
                return [x, y].concat();
            }
        }
        self.plain()
    }

    /// A soft-dual packet (with the decode knob, on by default: the delta register's `L3-SD-FAMILY`), half
    /// the time with a memory second (the Xmem and the Ymem, `L3-SD-MEM`) and half with a MAR second (`L3-SD-MAR`),
    /// its members plain rows drawn to run ([`soft_dual`] with `sane`).
    fn soft_pair(&mut self) -> Vec<u8> {
        let (mem, mar) = self.soft;
        let form = if self.rng.chance(1, 2) {
            SoftForm::Mar
        } else {
            SoftForm::Mem
        };
        let members = if form == SoftForm::Mem { mem } else { mar };
        if members.is_empty() {
            return self.plain();
        }
        soft_dual(self.rng, self.dec, form, members, PROGRAM_DRAW)
    }

    /// A critical section as the firmware writes them: `bit(ST1, #INTM) = #1`, one to six plain instructions,
    /// `bit(ST1, #INTM) = #0` (rows 85 and 84 on INTM's place) -- a request inside it meets the pre-2.2 INTM window
    /// (SPRU371F §2.10.2.8) or waits for the clear, five packets on.
    fn critical_section(&mut self) -> Vec<u8> {
        let (_, bit) = status::place(self.dec.model(), Flag::Intm).expect("both layouts place INTM");
        let mut out = self.enc(85, &[0, u32::from(bit)]);
        for _ in 0..1 + self.rng.below(6) {
            out.extend(self.plain());
        }
        out.extend(self.enc(84, &[0, u32::from(bit)]));
        out
    }

    /// `repeat(#k)` (k 0..=3) or `while (cond && (RPTC < #k)) repeat` over a repeatable instruction.
    fn single_repeat(&mut self) -> Vec<u8> {
        if self.coverage && self.rng.chance(1, 2) {
            return self.csr_repeat();
        }
        let k = self.rng.below(4) as u32;
        let head = if self.rng.chance(1, 2) {
            self.enc(98, &[0, k])
        } else {
            let cond = self.cond();
            self.enc(1, &[0, cond, k])
        };
        let r = self.rng.pick(self.repeatable);
        [head, insn_sane(self.rng, self.dec, r, 0, program_smem)].concat()
    }

    /// `CSR = k12` (k 0..=3), then `repeat(CSR)`, `repeat(CSR), CSR += TAx` (T0 or T1: small), `CSR += k4` or
    /// `CSR -= k4` over a repeatable instruction ([`Shape::coverage`]).
    fn csr_repeat(&mut self) -> Vec<u8> {
        let k = self.rng.below(4) as u32;
        let load = self.enc(47, &[0, k]);
        let head = match self.rng.below(4) {
            0 => self.enc(90, &[0]),
            1 => {
                let t = 4 + self.rng.below(2) as u32;
                self.enc(91, &[0, t])
            }
            2 => {
                let k4 = self.rng.below(16) as u32;
                self.enc(92, &[0, k4])
            }
            _ => {
                let k4 = self.rng.below(16) as u32;
                self.enc(93, &[0, k4])
            }
        };
        let r = self.rng.pick(self.repeatable);
        [load, head, insn_sane(self.rng, self.dec, r, 0, program_smem)].concat()
    }

    /// `push(src, Smem) || mmap()` of a memory-mapped register at a direct address ([`Shape::coverage`]): the word read
    /// with SP moved.
    fn push_mmr(&mut self) -> Vec<u8> {
        let src = self.rng.below(16) as u32;
        let a = (self.rng.bits(7) as u32) << 1;
        let mut out = self.enc(311, &[a, src]);
        out.push(0x98);
        out
    }

    /// `if (cond) execute(AD_unit)` or `(D_unit)` over a plain instruction: the form alone (0x96) before it, or the
    /// paired head the decode knob names (0x9E) after it, the two a pair of at most six bytes (`L3-XCC-9E`); in the
    /// shape that asks for it, half the time the other paired head instead (`xcc_after`, [`Shape::xcc_after`]).
    fn xcc(&mut self) -> Vec<u8> {
        let ad = self.rng.chance(1, 2);
        let cond = self.cond();
        if self.xcc_after && self.dec.knobs().xcc_after_previous && self.rng.chance(1, 2) {
            return self.xcc_after(ad, cond);
        }
        if self.rng.chance(1, 2) {
            return [self.enc(if ad { 218 } else { 219 }, &[cond]), self.plain()].concat();
        }
        let row = match (self.dec.knobs().xcc_second_head, ad) {
            (0x9E, true) => 225,
            (0x9E, false) => 226,
            (_, true) => 227,
            (_, false) => 228,
        };
        for _ in 0..8 {
            let r = self.rng.pick(self.plain);
            let x = insn_sane(self.rng, self.dec, r, 0, program_smem);
            if x.len() <= 4 {
                return [x, self.enc(row, &[cond])].concat();
            }
        }
        [self.enc(if ad { 218 } else { 219 }, &[cond]), self.plain()].concat()
    }

    /// The other paired head (0x9F, `L3-XCC-9F`) after a plain instruction, deciding for a plain instruction or a pair
    /// after them. Half the time the instruction before it is `Tn = k4` and the condition tests Tn against 0, which the
    /// condition must read as the pair starts.
    fn xcc_after(&mut self, ad: bool, cond: u32) -> Vec<u8> {
        let row = match (self.dec.knobs().xcc_second_head, ad) {
            (0x9E, true) => 227,
            (0x9E, false) => 228,
            (_, true) => 225,
            (_, false) => 226,
        };
        let then = if self.rng.chance(1, 2) {
            self.plain()
        } else {
            self.pair()
        };
        if self.rng.chance(1, 2) {
            let n = self.rng.below(4) as u32;
            let k = self.rng.below(16) as u32;
            // Tn == #0 or Tn != #0 (Table 6-2: the relation's code, then the register's)
            let tested = if self.rng.chance(1, 2) { 0x04 + n } else { 0x14 + n };
            return [self.enc(69, &[0, k, 4 + n]), self.enc(row, &[tested]), then].concat();
        }
        for _ in 0..8 {
            let r = self.rng.pick(self.plain);
            let x = insn_sane(self.rng, self.dec, r, 0, program_smem);
            if x.len() <= 4 {
                return [x, self.enc(row, &[cond]), then].concat();
            }
        }
        [self.enc(if ad { 218 } else { 219 }, &[cond]), then].concat()
    }

    /// A block repeat at nesting `depth`: the count (BRC0, or BRC1 and BRS1 inside a loop), `localrepeat` or
    /// `blockrepeat` (only `localrepeat` inside a `localrepeat`: SPRU371F Table 2-11 has no code for a block loop
    /// inside a local one), and a body of two to four items whose last is plain. REA = the end of the repeat
    /// instruction plus `l`, the last item's offset in the body.
    fn block(&mut self, depth: u8, at: u32, in_local: bool) -> Vec<u8> {
        let k = self.rng.below(3) as u32;
        let count = self.enc(if depth == 0 { 48 } else { 49 }, &[0, k]);
        let local = in_local || self.rng.chance(1, 2);
        let head_len: u32 = if local { 2 } else { 3 };
        let body_at = at + count.len() as u32 + head_len;
        let n = 2 + self.rng.below(3);
        let mut body = Vec::new();
        for _ in 0..n - 1 {
            let item = self.item(depth + 1, body_at + body.len() as u32, local);
            body.extend(item);
        }
        if self.coverage && self.rng.chance(1, 3) {
            // a standalone XCC before the loop's last bundle ([`Shape::coverage`])
            let ad = self.rng.chance(1, 2);
            let cond = self.cond();
            body.extend(self.enc(if ad { 218 } else { 219 }, &[cond]));
        }
        let l = body.len() as u32;
        body.extend(self.plain());
        let head = match (local, l) {
            (true, 0..=0x7F) => self.enc(97, &[0, l]),
            (true, _) if !in_local => return self.simple_block(depth),
            (true, _) => return self.plain(),
            (false, _) => self.enc(7, &[0, l]),
        };
        [count, head, body].concat()
    }

    /// A two-instruction `blockrepeat` (when a local loop's body outgrew `localrepeat`'s 7-bit offset).
    fn simple_block(&mut self, depth: u8) -> Vec<u8> {
        let k = self.rng.below(3) as u32;
        let count = self.enc(if depth == 0 { 48 } else { 49 }, &[0, k]);
        let a = self.plain();
        let b = self.plain();
        let head = self.enc(7, &[0, a.len() as u32]);
        [count, head, a, b].concat()
    }

    /// One item at `depth` placed at byte address `at` (`in_local`: inside a local loop).
    fn item(&mut self, depth: u8, at: u32, in_local: bool) -> Vec<u8> {
        match self.rng.below(24) {
            0..=9 => self.plain(),
            // a pair slot holds a soft-dual packet half the time where the decoder takes them; in the soft-dual shape
            // every time, where the decoder refuses them too (revision 2: both machines must refuse them alike)
            10..=12 if self.soft_forced || (self.dec.soft_dual_head(0x8A) && self.rng.chance(1, 2)) => self.soft_pair(),
            10..=12 => self.pair(),
            13 | 14 => self.single_repeat(),
            15 | 16 if depth < 2 && self.nest => self.block(depth, at, in_local),
            17 => {
                let l = SUB.wrapping_sub(at + 3) & 0xFFFF;
                self.enc(5, &[0, l])
            }
            18 => self.xcc(),
            19 if depth == 0 => {
                let skip = self.plain();
                [self.enc(96, &[0, skip.len() as u32]), skip].concat()
            }
            20 | 21 if self.sections => self.critical_section(),
            22 if self.coverage => self.push_mmr(),
            20..=23 if self.xcc_after => self.xcc(),
            _ => self.plain(),
        }
    }
}

/// What a program holds beyond the program differential's defaults. The default adds nothing: the same programs from
/// the same random stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    /// A soft-dual packet in every pair slot, whatever the decoder takes (the default places one in half the slots
    /// where the decoder takes them, the delta register's `L3-SD-FAMILY`). Where it refuses them -- the knob off -- a
    /// machine must refuse them as the other does.
    pub soft_dual: bool,
    /// The interrupt service routine opens INTM first (`bit(ST1, #INTM) = #0`), so a request can interrupt it:
    /// interrupts nest, each with its context save.
    pub nesting: bool,
    /// Critical sections among the items: INTM set, a few instructions, INTM cleared — so requests meet the pre-2.2
    /// INTM window at random boundaries.
    pub intm_sections: bool,
    /// **The bundle kinds the code translator takes** among the items: single repeats from CSR (`repeat(CSR)`
    /// with CSR moved by a T register or a constant, CSR loaded small first), a standalone `XCC` before a block
    /// repeat's last bundle, `push(src, Smem) || mmap()` of a memory-mapped register.
    pub coverage: bool,
    /// The other paired head of `if (cond) execute(...)` (0x9F, the delta register's `L3-XCC-9F`), where the decoder
    /// adopts its reading: execute-conditionally in about a fifth of the items, half of those that head after a plain
    /// instruction and before the plain instruction or pair it decides for.
    pub xcc_after: bool,
}

/// A random program of `items` top-level items. `nest` allows block repeats (off under C54CM = 1, where only one
/// level exists and nesting takes the C54x context convention).
#[must_use]
pub fn program(rng: &mut Rng, dec: &Decoder, model: PageModel, items: usize, nest: bool) -> Program {
    program_shaped(rng, dec, model, items, nest, Shape::default())
}

/// [`program`] with `shape`'s additions.
#[must_use]
pub fn program_shaped(
    rng: &mut Rng,
    dec: &Decoder,
    model: PageModel,
    items: usize,
    nest: bool,
    shape: Shape,
) -> Program {
    let plain = plain_rows(model);
    let repeatable: Vec<u16> = plain.iter().copied().filter(|r| !not_repeatable(*r)).collect();
    let paired: Vec<u16> = plain.iter().copied().filter(|r| dec.layout(*r).has_e()).collect();
    let quiet: Vec<u16> = plain.iter().copied().filter(|r| !uses_stack(*r)).collect();
    let soft_mem = soft_mem_rows(dec, &plain);
    let soft_mar = soft_mar_firsts(dec, &plain);
    let mut g = Gen {
        rng,
        dec,
        plain: &plain,
        repeatable: &repeatable,
        paired: &paired,
        quiet: &quiet,
        soft: (&soft_mem, &soft_mar),
        nest,
        soft_forced: shape.soft_dual,
        sections: shape.intm_sections,
        coverage: shape.coverage,
        xcc_after: shape.xcc_after,
    };
    let mut main = Vec::new();
    for _ in 0..items {
        let at = CODE + main.len() as u32;
        let it = g.item(0, at, false);
        main.extend(it);
    }
    // goto L7 with L = -2: a branch to itself
    main.extend(g.enc(96, &[0, 0x7E]));
    let mut sub = Vec::new();
    for _ in 0..1 + g.rng.below(3) {
        sub.extend(g.quiet());
    }
    sub.extend(g.enc(94, &[0]));
    let mut isr = Vec::new();
    if shape.nesting {
        // bit(ST1, k4) = #0 on INTM's place (row 84): the routine opens interrupts first
        let (_, bit) = status::place(model, Flag::Intm).expect("both layouts place INTM");
        isr.extend(g.enc(84, &[0, u32::from(bit)]));
    }
    for _ in 0..1 + g.rng.below(2) {
        isr.extend(g.quiet());
    }
    isr.extend(g.enc(95, &[0]));
    Program { main, sub, isr }
}

/// Puts `bytes` at `pc` followed by `nop`s (so no background byte pairs with the instruction).
pub(crate) fn put_code(mem: &mut Memory, pc: u32, bytes: &[u8]) {
    let mut b = bytes.to_vec();
    b.extend_from_slice(&[NOP; 8]);
    mem.put_prog(pc, &b);
}

/// Writes a program, its vector table (every vector to [`ISR`]) and `nop` padding after each routine.
pub fn place(mem: &mut Memory, p: &Program) {
    put_code(mem, CODE, &p.main);
    put_code(mem, SUB, &p.sub);
    put_code(mem, ISR, &p.isr);
    let base = u32::from(VEC_PTR) << 8;
    for v in 0..32u32 {
        mem.put_prog(base + v * 8, &[0x00, (ISR >> 16) as u8, (ISR >> 8) as u8, ISR as u8]);
    }
}

/// Tames a random state for a program: data pointers in page 1, away from the MMR offsets and inside a circular
/// buffer of 8..=16 words (so a circular pointer starts valid and a short offset fits), one pointer in four circular,
/// T0/T1 small enough to step it, the stacks and vectors at the program's places, C54CM off when loops nest, no
/// pending interrupt flags.
pub fn tame(rng: &mut Rng, model: PageModel, st: &mut MachineState, nest: bool) {
    let bk = 8 + rng.below(9) as u16;
    st.bk = [bk; 3];
    let mask = (1u16 << (16 - bk.leading_zeros())) - 1;
    for p in st.ar.iter_mut().chain(core::iter::once(&mut st.cdp)) {
        let base = 0x0100 + rng.below(0xDF00) as u16;
        *p = (base & !mask) | rng.below(u64::from(bk)) as u16;
    }
    for t in &mut st.t[0..2] {
        *t = (rng.below(5) as i16 - 2) as u16;
    }
    st.dp = 0x0100 + rng.below(0xF000) as u16;
    match model {
        PageModel::Rev2 => {
            st.arh = [1; 8];
            st.cdph = 1;
            st.dph = 1;
            st.sph = 0;
        }
        PageModel::Lead3Mdp => {
            st.mdp05 = 1;
            st.mdp67 = 1;
            st.dph = 1;
        }
    }
    (st.sp, st.ssp) = STACKS;
    st.ivpd = VEC_PTR;
    st.ivph = VEC_PTR;
    st.ifr = [0, 0];
    st.pc = CODE;
    for b in &mut st.bsa {
        *b &= 0x0FFF;
    }
    if nest {
        set_flag(model, st, Flag::C54cm, false);
    }
    // a pointer is circular one time in four
    for n in 0..8 {
        set_flag(model, st, Flag::Arlc(n), rng.chance(1, 4));
    }
    set_flag(model, st, Flag::Cdplc, rng.chance(1, 4));
    canonical(model, st);
}
