// SPDX-License-Identifier: MPL-2.0

//! The address engine, translated (`ngfxe-cpu-c55x::unit::ea`, line for line): `Smem`/`Lmem`, `Xmem`/`Ymem` and
//! `Cmem` to fast-path data addresses, their pointer modifications as address-phase writes. The circular rules
//! SPRU371F §6.11.2 leaves undefined when broken are guards (the interpreter stops there). A pointer's page is, under
//! the Lead3's page model, MDP05/MDP67 (ARn) or MDP (CDP), known at translation; under revision 2's its own high part
//! (ARnH, CDPH), taken at its entry value and checked at the block's entry ([`high_part`]). The decode tables are
//! `ngfxe_cpu_c55x::xlat`'s.

use ngfxe_cpu_c55x::status::Mode;
use ngfxe_cpu_c55x::xlat::{
    Dual, Modifier, Op, Ptr, Size, ar_modifier, cdp_modifier, cmem_modifier, dual_kind, dual_modifier,
};
use ngfxe_cpu_c55x::{C55xBus, MmrPages, Stop};
use ngfxe_isa_c55x::operand::MemMode;

use alloc::vec::Vec;

use super::{BusRules, Translated, Tx, no};
use crate::field::C55xFields as _;
use crate::frame::MMR_END;
use ngfxe_xlat::build::Untranslatable;
use ngfxe_xlat::ir::{Bin, Field, Un, Val};

/// A refusal of the core's [`ar_modifier`] (code `1000`, which the special group takes), untranslatable.
fn unassigned(_: Stop) -> Untranslatable {
    no("an AR operand code the table does not assign")
}

/// One pointer's address stage: the offset in its page (BSA added when circular), the new value if it changes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stage {
    pub(super) ptr: Ptr,
    pub(super) offset: Val,
    pub(super) update: Option<Val>,
}

fn ptr_field(p: Ptr) -> Field {
    match p {
        Ptr::Ar(n) => Field::AR[usize::from(n & 7)],
        Ptr::Cdp => Field::CDP,
    }
}

/// A dual operand code's pointer and modifier (Table 6-2's `MMM` codes, which ARMS does not change).
fn dual_ptr(code: u8) -> (Ptr, Modifier) {
    (Ptr::Ar((code >> 3) & 7), dual_modifier(u32::from(code)))
}

/// An indirect single operand's pointer and modifier (`ea::single`): CDP's by its mode, an AR's by its code, ARMS read
/// only for the codes it changes (Table 6-2's `1001`–`1111`); `None` for a form with no pointer.
fn form_ptr(t: &mut Tx, form: MemMode, k16: u16) -> Translated<Option<(Ptr, Modifier)>> {
    Ok(match form {
        MemMode::Cdp(i) => Some((Ptr::Cdp, cdp_modifier(i, k16))),
        MemMode::Ar { n, code } => {
            let arms = if code >= 9 { t.mode(Mode::Arms)? } else { false };
            Some((Ptr::Ar(n), ar_modifier(code, arms, k16).map_err(unassigned)?))
        }
        _ => None,
    })
}

/// The buffer of an AR's circular addressing: BK03's for AR0–AR3, and for every AR when C54CM = 1; BK47's else.
const fn bk_index(n: u8, c54cm: bool) -> usize {
    if n & 7 < 4 || c54cm { 0 } else { 1 }
}

/// The reverse-carry move of `*(ARn ± T0B)` (`ea::rev_add`, `ea::rev_sub`): `v` moved by `t0` with the carry
/// propagated from bit 15 down.
fn rev_move(t: &mut Tx, v: Val, t0: Val, sub: bool) -> Val {
    let (ra, rb) = (t.b.un(Un::Rev16, v), t.b.un(Un::Rev16, t0));
    let s = if sub { t.b.sub(ra, rb) } else { t.b.add(ra, rb) };
    let s = t.b.zext(s, 16);
    t.b.un(Un::Rev16, s)
}

/// Circular buffer `k`'s size (known, guarded at the entry), 0 on the Lead3 refused (`circ_check`'s stop).
fn circ_size(t: &mut Tx, k: usize) -> Translated<i64> {
    let bk = known(t, Field::BK[k], i64::from(t.snap.bk[k]))?;
    if bk == 0 && !t.rev2() {
        return Err(no("circular addressing with a zero buffer size"));
    }
    Ok(bk)
}

/// The bits of a pointer that are its index in a buffer of `bk` words, not 0.
const fn index_mask(bk: i64) -> i64 {
    let nbits = 16 - (bk as u16).leading_zeros();
    if nbits >= 16 { 0xFFFF } else { (1 << nbits) - 1 }
}

/// Pointer `v`'s index in a buffer of `bk` words, not 0, and the mask that takes it ([`index_mask`]). On the Lead3
/// guarded inside the buffer: an index outside is the interpreter's (`L3-CIRC-INDEX`). Revision 2's is taken from
/// wherever it is (`R2-CIRC-INDEX`).
fn circ_index(t: &mut Tx, bk: i64, v: Val) -> Translated<(i64, Val)> {
    let mask = index_mask(bk);
    let index = t.b.and(v, Val::C(mask));
    if !t.rev2() {
        let ok = t.b.ltu(index, Val::C(bk));
        t.guard(ok)?;
    }
    Ok((mask, index))
}

/// Pointer `v` of a circular buffer of `bk` words, not 0, moved by `d` (`ea::circ_step`), the step guarded by
/// `ea::circ_check`'s rule: `|d|` at most `bk` on the Lead3 (`L3-CIRC-STEP`); on revision 2 any step whose one
/// correction leaves an index the mask holds (`R2-CIRC-STEP`), as every step of at most `bk` does from any index.
fn circ_step(t: &mut Tx, v: Val, index: Val, mask: i64, bk: i64, d: Val) -> Translated<Val> {
    if !t.rev2() {
        let lo_ok = t.b.ge_s(d, Val::C(-bk));
        let hi_ok = t.b.les(d, Val::C(bk));
        let ok = t.b.and(lo_ok, hi_ok);
        t.guard(ok)?;
    }
    // the index the buffer's guard took (not formed again)
    let s = t.b.add(index, d);
    // d >= 0: s >= bk ? s - bk : s; d < 0: s < 0 ? s + bk : s
    let ge = t.b.ge_s(s, Val::C(bk));
    let down = t.b.sub(s, Val::C(bk));
    let pos = t.b.select(ge, down, s);
    let lt = t.b.lts(s, Val::C(0));
    let up = t.b.add(s, Val::C(bk));
    let neg = t.b.select(lt, up, s);
    let dneg = t.b.lts(d, Val::C(0));
    let moved = t.b.select(dneg, neg, pos);
    if t.rev2() && !matches!(d, Val::C(k) if k.abs() <= bk) {
        let ok = t.b.ltu(moved, Val::C(mask + 1));
        t.guard(ok)?;
    }
    // under the guards the move lies inside the mask, so no mask is applied (a value under a failing guard is never
    // written)
    let hi = t.b.and(v, Val::C(!mask & 0xFFFF));
    Ok(t.b.or(hi, moved))
}

/// The page a pointer addresses in: MDP05 for AR0–AR5, MDP67 for AR6–AR7, MDP for CDP (untranslatable where MDP and
/// MDP05 differ: the CDP-page tripwire counts).
///
/// Under revision 2's page model its own high part ([`high_part`]).
fn page(t: &mut Tx, p: Ptr) -> Translated<Val> {
    if t.rev2() {
        return Ok(high_part(t, p));
    }
    Ok(match p {
        Ptr::Ar(n) if n & 7 <= 5 => t.rd_ad(Field::MDP05),
        Ptr::Ar(_) => t.rd_ad(Field::MDP67),
        Ptr::Cdp => {
            // the tripwire compares the pages as the member's execute phase reads them (`Exec::cdp_access`'s view: a
            // pair's second that ran first has moved them), the page is the address phase's
            let (a, b) = (t.rd(Field::DPH), t.rd(Field::MDP05));
            match (a, b) {
                (Val::C(x), Val::C(y)) if x == y => t.rd_ad(Field::DPH),
                _ => return Err(no("CDP's page differs from MDP05 (the CDP-page tripwire)")),
            }
        }
    })
}

/// Pointer `p`'s high part, its page under revision 2's page model (`ea::ar_page`, `ea::cdp_page`): a constant where the
/// block knows it or finds it as at its entry (then checked there, once, as [`known`]'s), else the value the block, or
/// the member that ran before in its pair, wrote.
pub(super) fn high_part(t: &mut Tx, p: Ptr) -> Val {
    let (f, snap) = match p {
        Ptr::Ar(n) => (Field::ARH[usize::from(n & 7)], t.snap.arh[usize::from(n & 7)]),
        Ptr::Cdp => (Field::CDPH, t.snap.cdph),
    };
    let v = t.rd_ad(f);
    let snap = i64::from(snap);
    if matches!(v, Val::V(_)) && !t.b.is_dirty(f) && !t.bundle_wrote(f) && t.b.check_at_entry(f, snap) {
        return Val::C(snap);
    }
    v
}

/// A register's value as a constant: known at translation, or checked at entry against `snap` (a field the block has
/// not written).
fn known(t: &mut Tx, f: Field, snap: i64) -> Translated<i64> {
    match t.rd_ad(f) {
        Val::C(v) => Ok(v),
        Val::V(_) => {
            if t.b.is_dirty(f) || t.member_wrote(f) {
                return Err(no("a register needed constant, written in the block"));
            }
            // checked once at the entry (an exit 2: not this variant), not at each use
            if !t.b.check_at_entry(f, snap) {
                return Err(no("a register needed constant, written in the block or its loop"));
            }
            Ok(snap)
        }
    }
}

/// **An indirect operand that walks**: a repeat's every iteration takes the word at the pointer and moves it by one
/// step, the same each time ([`super::sums`]).
#[derive(Clone, Copy, Debug)]
pub(super) struct Walk {
    /// The pointer and its value before the repeat.
    pub(super) field: Field,
    pub(super) at: Val,
    /// The step.
    pub(super) step: Step,
    /// The buffer it moves round, and the buffer's start, added to the pointer (0 for a linear one).
    pub(super) ring: Option<Ring>,
    pub(super) start: Val,
    /// What its page adds to a fast-path address ([`Tx::data`]).
    pub(super) page: i64,
}

/// A walk's step: a constant, or a register's signed value added or subtracted.
#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    By(i64),
    Up(Val),
    Down(Val),
}

/// A circular buffer's size in words, not 0, and the pointer's bits that are its index.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ring {
    pub(super) size: i64,
    pub(super) mask: i64,
}

/// Pointer `p` under `m` as a walk; `circ`: whether it is circular.
///
/// # Errors
/// A modifier that is no step after the address, a page not known here or outside the fast path's, a linear pointer on
/// the registers at the block's entry, C54CM (whose T0 is AR0, a pointer itself).
fn walk(t: &mut Tx, p: Ptr, m: Modifier, circ: bool) -> Translated<Walk> {
    if t.mode(Mode::C54cm)? {
        return Err(no("a walk under C54CM"));
    }
    let snap = match p {
        Ptr::Ar(n) => t.snap.ar[usize::from(n & 7)],
        Ptr::Cdp => t.snap.cdp,
    };
    if !circ && u32::from(snap) < MMR_END {
        return Err(no("a walk from the registers"));
    }
    let page = match page(t, p)? {
        Val::C(0) => 0,
        Val::C(1) if t.opts.pages > 1 => 1 << 16,
        _ => return Err(no("a walk past the fast path's pages")),
    };
    let step = match m {
        Modifier::None => Step::By(0),
        Modifier::PostInc => Step::By(1),
        Modifier::PostDec => Step::By(-1),
        Modifier::PostAddT0 => Step::Up(t.rd_ad(Field::T[0])),
        Modifier::PostSubT0 => Step::Down(t.rd_ad(Field::T[0])),
        Modifier::PostAddT1 => Step::Up(t.rd_ad(Field::T[1])),
        Modifier::PostSubT1 => Step::Down(t.rd_ad(Field::T[1])),
        _ => return Err(no("no walk: its pointer does not move by a step after the address")),
    };
    let (mut ring, mut start) = (None, Val::C(0));
    if circ {
        let (k, bsa) = match p {
            Ptr::Ar(n) => (bk_index(n, false), Field::BSA[usize::from((n & 7) / 2)]),
            Ptr::Cdp => (2, Field::BSA[4]),
        };
        start = t.rd_ad(bsa);
        // a pointer that stands still reads no BK; a buffer of no words moves it as a linear one (`stage`)
        let size = if matches!(m, Modifier::None) {
            0
        } else {
            circ_size(t, k)?
        };
        if size != 0 {
            ring = Some(Ring {
                size,
                mask: index_mask(size),
            });
        }
    }
    Ok(Walk {
        field: ptr_field(p),
        at: t.rd_ad(ptr_field(p)),
        step,
        ring,
        start,
        page,
    })
}

/// Whether the operands of `o` are the data memory's by their qualifiers (`.CR` and `.LR` aside).
fn in_data<B: C55xBus>(o: &Op<B>) -> Translated<()> {
    use ngfxe_isa_c55x::table::Qual;
    let q = o.insn.quals();
    if [Qual::Mmap, Qual::PortRead, Qual::PortWrite]
        .into_iter()
        .any(|x| q.has(x))
    {
        return Err(no("a qualifier that moves an operand elsewhere"));
    }
    Ok(())
}

/// `Xmem` and `Ymem` as walks.
pub(super) fn dual_walks<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<[Walk; 2]> {
    in_data(o)?;
    let one = |t: &mut Tx, code: u32| {
        let p = Ptr::Ar(((code >> 3) & 7) as u8);
        let circ = circular(t, qcirc(o)?, p)?;
        walk(t, p, dual_modifier(code), circ)
    };
    Ok([one(t, o.f(b'm'))?, one(t, o.f(b'n'))?])
}

/// `Cmem` as a walk.
pub(super) fn cmem_walk<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<Walk> {
    in_data(o)?;
    let circ = circular(t, qcirc(o)?, Ptr::Cdp)?;
    walk(t, Ptr::Cdp, cmem_modifier(o.f(b'c')), circ)
}

/// An indirect `Smem` as a walk.
pub(super) fn smem_walk<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<Walk> {
    in_data(o)?;
    let (Some(form), Some((_, ext))) = (o.mem_form(), o.mem()) else {
        return Err(no("no memory operand"));
    };
    let (p, m) = form_ptr(t, form, ext as u16)?.ok_or(no("no walk: an operand without a pointer"))?;
    let circ = circular(t, qcirc(o)?, p)?;
    walk(t, p, m, circ)
}

/// The address stage of pointer `p` under `m` (`ngfxe_cpu_c55x::unit::ea::stage`), from the registers the member's
/// address phase reads; `circ`: whether the pointer is circular.
pub(super) fn stage(t: &mut Tx, p: Ptr, m: Modifier, size: Size, circ: bool) -> Translated<Stage> {
    let v = t.rd_ad(ptr_field(p));
    let unit: i64 = match size {
        Size::Word => 1,
        Size::Long => 2,
    };
    let c54cm = t.mode(Mode::C54cm)?;
    let t0 = if c54cm {
        t.rd_ad(Field::AR[0])
    } else {
        t.rd_ad(Field::T[0])
    };
    let t1 = t.rd_ad(Field::T[1]);
    let w16 = |t: &mut Tx, x: Val| t.b.zext(x, 16);
    t.bundle.bent |= circ || matches!(m, Modifier::PostAddT0B | Modifier::PostSubT0B);
    // a circular pointer's buffer: which size register's, its start
    let buffer = circ.then(|| match p {
        Ptr::Ar(n) => (bk_index(n, c54cm), Field::BSA[usize::from((n & 7) / 2)]),
        Ptr::Cdp => (2, Field::BSA[4]),
    });
    // on revision 2 a buffer of no words moves its pointer as a linear one (`R2-CIRC-ZERO`), its start added
    let moves = !matches!(m, Modifier::None | Modifier::PostAddT0B | Modifier::PostSubT0B);
    let start = match buffer {
        Some((k, bsa)) if moves && t.rev2() && circ_size(t, k)? == 0 => Some(bsa),
        _ => None,
    };
    if !circ || start.is_some() {
        let add = |t: &mut Tx, a: Val, b: Val| {
            let s = t.b.add(a, b);
            w16(t, s)
        };
        let sub = |t: &mut Tx, a: Val, b: Val| {
            let s = t.b.sub(a, b);
            w16(t, s)
        };
        let (index, new) = match m {
            Modifier::None => (v, None),
            Modifier::PostInc => (v, Some(add(t, v, Val::C(unit)))),
            Modifier::PostDec => (v, Some(sub(t, v, Val::C(unit)))),
            Modifier::PostAddT0 => (v, Some(add(t, v, t0))),
            Modifier::PostSubT0 => (v, Some(sub(t, v, t0))),
            Modifier::PostAddT1 => (v, Some(add(t, v, t1))),
            Modifier::PostSubT1 => (v, Some(sub(t, v, t1))),
            Modifier::PostAddT0B | Modifier::PostSubT0B => (v, Some(rev_move(t, v, t0, m == Modifier::PostSubT0B))),
            Modifier::IndexT0 => (add(t, v, t0), None),
            Modifier::IndexT1 => (add(t, v, t1), None),
            Modifier::Index(k) => (add(t, v, Val::C(i64::from(k))), None),
            Modifier::PreInc => {
                let n = add(t, v, Val::C(unit));
                (n, Some(n))
            }
            Modifier::PreDec => {
                let n = sub(t, v, Val::C(unit));
                (n, Some(n))
            }
            Modifier::PreAdd(k) => {
                let n = add(t, v, Val::C(i64::from(k)));
                (n, Some(n))
            }
        };
        return match start {
            Some(bsa) => based(t, p, bsa, index, new),
            None => Ok(Stage {
                ptr: p,
                offset: index,
                update: new,
            }),
        };
    }
    // circular (`circular_stage`): the buffer's size known (guarded), its rules guarded
    let (k, bsa_f) = buffer.ok_or(no("a circular pointer without its buffer"))?;
    if matches!(m, Modifier::PostAddT0B | Modifier::PostSubT0B) {
        // a bit-reversed pointer configured circular (`L3-REV-CIRC`, `R2-REV-CIRC`): held to no buffer (BK not read, no
        // buffer rule), moved with reverse carry as a linear one is, its BSAxx added to the address
        let update = Some(rev_move(t, v, t0, m == Modifier::PostSubT0B));
        return based(t, p, bsa_f, v, update);
    }
    // Only a move uses BK (L3-CIRC-INDEX, R2-CIRC-INDEX). A plain read or write still adds BSAxx and checks the sum.
    if matches!(m, Modifier::None) {
        return based(t, p, bsa_f, v, None);
    }
    let bk = circ_size(t, k)?;
    let (mask, index) = circ_index(t, bk, v)?;
    let signed = |t: &mut Tx, x: Val| t.b.sext(x, 16);
    // a move by a value the program gives, and by the operand's size
    let step = |t: &mut Tx, d: Val| circ_step(t, v, index, mask, bk, d);
    let fixed = |t: &mut Tx, d: i64| circ_step(t, v, index, mask, bk, Val::C(d));
    let (idx_v, update) = match m {
        Modifier::None => unreachable!(),
        Modifier::PostInc => (v, Some(fixed(t, unit)?)),
        Modifier::PostDec => (v, Some(fixed(t, -unit)?)),
        Modifier::PostAddT0 => {
            let d = signed(t, t0);
            (v, Some(step(t, d)?))
        }
        Modifier::PostSubT0 => {
            let d = signed(t, t0);
            let d = t.b.sub(Val::C(0), d);
            (v, Some(step(t, d)?))
        }
        Modifier::PostAddT1 => {
            let d = signed(t, t1);
            (v, Some(step(t, d)?))
        }
        Modifier::PostSubT1 => {
            let d = signed(t, t1);
            let d = t.b.sub(Val::C(0), d);
            (v, Some(step(t, d)?))
        }
        Modifier::IndexT0 => {
            let d = signed(t, t0);
            (step(t, d)?, None)
        }
        Modifier::IndexT1 => {
            let d = signed(t, t1);
            (step(t, d)?, None)
        }
        Modifier::Index(k) => (step(t, Val::C(i64::from(k as i16)))?, None),
        Modifier::PreInc => {
            let n = fixed(t, unit)?;
            (n, Some(n))
        }
        Modifier::PreDec => {
            let n = fixed(t, -unit)?;
            (n, Some(n))
        }
        Modifier::PreAdd(k) => {
            let n = step(t, Val::C(i64::from(k as i16)))?;
            (n, Some(n))
        }
        Modifier::PostAddT0B | Modifier::PostSubT0B => unreachable!(),
    };
    based(t, p, bsa_f, idx_v, update)
}

/// A circular pointer's stage: its offset BSAxx (`bsa`) plus the index `v`, guarded not past FFFFh.
fn based(t: &mut Tx, ptr: Ptr, bsa: Field, v: Val, update: Option<Val>) -> Translated<Stage> {
    let bsa = t.rd_ad(bsa);
    let offset = t.b.add(bsa, v);
    let ok = t.b.bin(Bin::LeU, offset, Val::C(0xFFFF));
    t.guard(ok)?;
    Ok(Stage { ptr, offset, update })
}

/// `a::move_ta`'s move of a circular ARn (ARnLC set) by the signed value `d` ([`circ_step`]).
///
/// # Errors
/// A buffer size written in the block, or zero on the Lead3.
pub(super) fn circ_move(t: &mut Tx, n: u8, v: Val, d: Val) -> Translated<Val> {
    let c54cm = t.mode(Mode::C54cm)?;
    let bk = circ_size(t, bk_index(n, c54cm))?;
    if bk == 0 {
        // revision 2's alone: as a linear pointer (`R2-CIRC-ZERO`)
        let moved = t.b.add(v, d);
        return Ok(t.b.zext(moved, 16));
    }
    let (mask, index) = circ_index(t, bk, v)?;
    circ_step(t, v, index, mask, bk, d)
}

/// The instruction's `.CR` (`Some(true)`) or `.LR` (`Some(false)`) (`ea::quals`).
fn qcirc<B: C55xBus>(o: &Op<B>) -> Translated<Option<bool>> {
    use ngfxe_isa_c55x::table::Qual;
    let q = o.insn.quals();
    match (q.has(Qual::Cr), q.has(Qual::Lr)) {
        (true, true) => Err(no(".CR and .LR on one instruction")),
        (true, false) => Ok(Some(true)),
        (false, true) => Ok(Some(false)),
        _ => Ok(None),
    }
}

/// Whether pointer `p` is circular: `.CR`/`.LR` (`qc`), else its ARnLC/CDPLC.
fn circular(t: &mut Tx, qc: Option<bool>, p: Ptr) -> Translated<bool> {
    if let Some(c) = qc {
        return Ok(c);
    }
    t.mode(match p {
        Ptr::Ar(n) => Mode::arlc(n),
        Ptr::Cdp => Mode::Cdplc,
    })
}

/// The single operand's address (a fast-path data word) and its pointer update made (an address-phase write).
///
/// # Errors
/// An operand outside the fast path at translation (an MMR by `mmap()`, I/O, another page).
pub(super) fn smem<B: C55xBus>(t: &mut Tx, o: &Op<B>, size: Size) -> Translated<Val> {
    let (g, addr) = locate(t, o, size)?;
    if let Some(g) = g
        && let Some(u) = g.update
    {
        let f = ptr_field(g.ptr);
        t.wr_ad(f, u);
    }
    Ok(addr)
}

/// The single operand's address and its stage (the update not made).
fn locate<B: C55xBus>(t: &mut Tx, o: &Op<B>, size: Size) -> Translated<(Option<Stage>, Val)> {
    // a soft-dual member: its dual operand stands for its operand byte (`L3-SD-MEM`), Table 6-2's MMM codes. The first
    // member's word reaches an MMR as a single operand's does, where its offset or its pointer's entry value puts it
    // there (`L3-SD-XMEM-MMR`: the D bus; a write through it then stops, `Tx::write`). The second's `Ymem` reaches none
    // (`L3-SD-YMEM-MMR`) and a long word is open (`L3-SD-UNDECIDED`): the fast path's guard leaves the block, and the
    // interpreter raises the bus error or stops there
    if let Some(code) = o.dual_code() {
        let (p, m) = dual_ptr(code);
        let circ = circular(t, qcirc(o)?, p)?;
        let far = size == Size::Word && far_in_packets(t);
        if size == Size::Word && super::tx::BundleState::place(o) == t.bundle.first {
            let (g, a) = indirect_in(t, p, m, size, circ, far)?;
            if let Val::C(x) = a
                && x & super::rows::MMR_TAG != 0
            {
                t.bundle.xmem_mmr = true;
            }
            return Ok((g, a));
        }
        let g = stage(t, p, m, size, circ)?;
        let pg = page(t, p)?;
        let a = if far {
            t.data_far(pg, g.offset)?
        } else {
            t.data(pg, g.offset)?
        };
        return Ok((Some(g), a));
    }
    let (Some(form), Some((_, ext))) = (o.mem_form(), o.mem()) else {
        return Err(no("no memory operand"));
    };
    let k16 = ext as u16;
    let q = o.insn.quals();
    let (qr, qw) = (
        q.has(ngfxe_isa_c55x::table::Qual::PortRead),
        q.has(ngfxe_isa_c55x::table::Qual::PortWrite),
    );
    if qr || qw {
        // `ea::locate`'s I/O space under a port qualifier: a direct operand in PDP's page, an indirect one at its
        // offset (no K16 form reaches it), nothing else; under both qualifiers, the write one's (`q.write_port`)
        let kind = if qw { 2 } else { 1 };
        if q.has(ngfxe_isa_c55x::table::Qual::Mmap) {
            return Err(no("mmap() and port() on one operand (the interpreter stops)"));
        }
        if size == Size::Long {
            return Err(no("a long word in I/O space (the interpreter stops)"));
        }
        let k16_form = match form {
            MemMode::Cdp(i) => i >= 3,
            MemMode::Ar { code, .. } => matches!(code, 0b0110 | 0b0111),
            _ => false,
        };
        if k16_form {
            return Err(no("a K16 operand under a port qualifier (refused: BERR or a stop)"));
        }
        return match form {
            MemMode::Direct(d) => {
                let pdp = t.rd_ad(Field::PDP);
                let p = t.b.and(pdp, Val::C(0x1FF));
                let p = t.b.shl(p, 7);
                let p = t.b.or(p, Val::C(i64::from(d)));
                Ok((None, t.io_addr(p, kind)?))
            }
            MemMode::Port16 => Ok((None, t.io_addr(Val::C(i64::from(k16)), kind)?)),
            MemMode::Cdp(_) | MemMode::Ar { .. } => {
                // no K16 form here (refused above): CDP's modes 0-2, an AR's codes
                let (p, m) = form_ptr(t, form, k16)?.ok_or(no("an indirect operand without its pointer"))?;
                let circ = circular(t, qcirc(o)?, p)?;
                let g = stage(t, p, m, size, circ)?;
                Ok((Some(g), t.io_addr(g.offset, kind)?))
            }
            MemMode::Abs16 | MemMode::Abs23 => {
                Err(no("a port qualifier on an absolute operand (the interpreter stops)"))
            }
        };
    }
    match form {
        MemMode::Direct(d) if o.insn.quals().has(ngfxe_isa_c55x::table::Qual::Mmap) => {
            // mmap(@dma): MMR `dma` (DPH, DP and CPL taken as 0) -- a tagged constant the reads and writes map to the
            // register (`super::rows::MMR_TAG`)
            if d >= 0x60 {
                return Err(no("mmap() of a word past the MMRs"));
            }
            Ok((None, Val::C(super::rows::MMR_TAG | i64::from(d))))
        }
        MemMode::Direct(d) => {
            // `ea::direct`: DP (or SP under CPL) plus the offset, in DPH's (SPH's) page; an MMR when below 60h, in any
            // page the core has them in (`Ea::data_in`), taken as one when the base is known or at its entry value
            // (checked there)
            let cpl = t.mode(Mode::Cpl)?;
            let (page_f, base_f) = if cpl {
                (Field::SPH, Field::SP)
            } else {
                (Field::DPH, Field::DP)
            };
            let (cp, pend) = (t.b.checkpoint(), t.bundle.pending.len());
            let page = t.rd_ad(page_f);
            let base = t.rd_ad(base_f);
            let off = t.b.add(base, Val::C(i64::from(d)));
            let off = t.b.zext(off, 16);
            if let Val::C(o) = off
                && o < i64::from(MMR_END)
                && mmrs_at(t, page)?
            {
                return Ok((None, Val::C(super::rows::MMR_TAG | o)));
            }
            if matches!(off, Val::V(_)) && !t.member_wrote(base_f) {
                let snap = i64::from(if cpl { t.snap.sp } else { t.snap.dp });
                if (snap + i64::from(d)) & 0xFFFF < i64::from(MMR_END) && mmrs_at(t, page)? {
                    t.b.rollback(&cp);
                    t.bundle.pending.truncate(pend);
                    if t.b.check_at_entry(base_f, snap) {
                        let o = (snap + i64::from(d)) & 0xFFFF;
                        return Ok((None, Val::C(super::rows::MMR_TAG | o)));
                    }
                    let page = t.rd_ad(page_f);
                    let base = t.rd_ad(base_f);
                    let off = t.b.add(base, Val::C(i64::from(d)));
                    let off = t.b.zext(off, 16);
                    return Ok((None, t.data(page, off)?));
                }
            }
            Ok((None, data_sized(t, page, off, size)?))
        }
        MemMode::Abs16 if i64::from(k16) < i64::from(MMR_END) && mmrs_in(t, Field::DPH)? => {
            // an MMR in DPH's page (`Ea::data_in`)
            Ok((None, Val::C(super::rows::MMR_TAG | i64::from(k16))))
        }
        MemMode::Abs16 => {
            let page = t.rd_ad(Field::DPH);
            Ok((None, data_sized(t, page, Val::C(i64::from(k16)), size)?))
        }
        MemMode::Abs23
            if i64::from(ext & 0xFFFF) < i64::from(MMR_END) && mmrs_at(t, Val::C(i64::from(ext >> 16 & 0x7F)))? =>
        {
            Ok((None, Val::C(super::rows::MMR_TAG | i64::from(ext & 0xFFFF))))
        }
        MemMode::Abs23 => {
            let w = i64::from(ext & 0x7F_FFFF);
            Ok((None, data_sized(t, Val::C(w >> 16), Val::C(w & 0xFFFF), size)?))
        }
        MemMode::Port16 if size == Size::Long => Err(no("a long word in I/O space (the interpreter stops)")),
        MemMode::Port16 => Ok((None, t.io_addr(Val::C(i64::from(k16)), 0)?)),
        MemMode::Cdp(_) | MemMode::Ar { .. } => {
            let (p, m) = form_ptr(t, form, k16)?.ok_or(no("an indirect operand without its pointer"))?;
            let circ = circular(t, qcirc(o)?, p)?;
            indirect(t, p, m, size, circ)
        }
    }
}

/// Whether a direct or an absolute operand's word below 60h of page `page` is an MMR (`Ea::data_in`): in every page
/// under the Lead3's page model, in page 0 alone under revision 2's.
///
/// # Errors
/// A page not known at translation, under revision 2's.
fn mmrs_at(t: &Tx, page: Val) -> Translated<bool> {
    if t.rev2() { mmr_in(t, page) } else { Ok(true) }
}

/// [`mmrs_at`] in the page the register `f` holds, read only where it decides.
///
/// # Errors
/// As [`mmrs_at`].
fn mmrs_in(t: &mut Tx, f: Field) -> Translated<bool> {
    if !t.rev2() {
        return Ok(true);
    }
    let page = t.rd_ad(f);
    mmr_in(t, page)
}

/// Whether a pointer's word below 60h of page `page` is an MMR, as the core's MMR pages have it
/// ([`MmrPages`], `ngfxe_cpu_c55x::exec::Ea::data_on`); page 0's alone under revision 2's page model.
///
/// # Errors
/// A page not known at translation on a core some of whose pages hold memory there.
fn mmr_in(t: &Tx, page: Val) -> Translated<bool> {
    let pages = if t.rev2() {
        MmrPages::Below(1)
    } else {
        t.facts.mmr_pages
    };
    match (pages, page) {
        (MmrPages::Every, _) => Ok(true),
        (MmrPages::Below(p), Val::C(c)) => Ok(c < i64::from(p)),
        (MmrPages::Below(_), Val::V(_)) => Err(no("an MMR or memory, by a page not known")),
    }
}

/// A circular pointer's buffer start: its BSAxx and the snapshot's value of it.
fn circ_start(t: &Tx, p: Ptr) -> (Field, i64) {
    let i = match p {
        Ptr::Ar(n) => usize::from((n & 7) / 2),
        Ptr::Cdp => 4,
    };
    (Field::BSA[i], i64::from(t.snap.bsa[i]))
}

/// Whether circular pointer `p`, not moved by the bundle (`m`), reaches an MMR at the snapshot: BSAxx plus the pointer
/// below 60h (the full-rate speech codec reads AC3's high word so, `MACR.CR *AR7, *CDP+, AC1 :: MACR *AR0+, *CDP+, AC3`).
fn circ_on_mmr(t: &Tx, p: Ptr, m: Modifier) -> bool {
    let v = match p {
        Ptr::Ar(n) => t.snap.ar[usize::from(n & 7)],
        Ptr::Cdp => t.snap.cdp,
    };
    matches!(m, Modifier::None) && circ_start(t, p).1 + i64::from(v) < i64::from(MMR_END)
}

/// An indirect operand's address: the fast path's (guarded), or an MMR ([`mmr_in`]) where the offset is a constant
/// there or the pointer's entry value puts it there. In the second case the pointer is taken at that value, checked at
/// the entry (a context save's `PSH dbl(*ARn+)` over the MMRs; a loop reading an accumulator's word through a pointer
/// that does not move, a circular one with its buffer's start at its entry value too).
fn indirect(t: &mut Tx, p: Ptr, m: Modifier, size: Size, circ: bool) -> Translated<(Option<Stage>, Val)> {
    indirect_in(t, p, m, size, circ, true)
}

/// [`indirect`], its plain path's word another page's where `far` ([`data_sized`]: a single operand's), else the fast
/// path's alone (`Tx::data`: a soft-dual member's, but for [`far_in_packets`]). A linear pointer
/// of page 0 that was below 60h at the block's entry may be on a register still where the row asks ([`Tx::low_read`]).
fn indirect_in(t: &mut Tx, p: Ptr, m: Modifier, size: Size, circ: bool, far: bool) -> Translated<(Option<Stage>, Val)> {
    let tag = |off: i64| Val::C(super::rows::MMR_TAG | off);
    let low = t.low_read
        && size == Size::Word
        && !circ
        && matches!(p, Ptr::Ar(n) if u32::from(t.snap.ar[usize::from(n & 7)]) < MMR_END);
    let plain = |t: &mut Tx, pg: Val, off: Val| {
        if low && pg == Val::C(0) && matches!(off, Val::V(_)) {
            t.low_data(off)
        } else if far {
            data_sized(t, pg, off, size)
        } else {
            t.data(pg, off)
        }
    };
    let (cp, pend) = (t.b.checkpoint(), t.bundle.pending.len());
    let g = stage(t, p, m, size, circ)?;
    let pg = page(t, p)?;
    match (pg, g.offset) {
        // where the MMRs are in every page, it need not be known
        (pg, Val::C(off)) if off < i64::from(MMR_END) && mmr_in(t, pg)? => return Ok((Some(g), tag(off))),
        (_, Val::V(_)) if !circ || circ_on_mmr(t, p, m) => {
            // the snapshot's pointer reaches an MMR here: try the block specialised to it
            let f = ptr_field(p);
            let start = circ.then(|| circ_start(t, p));
            let snap = match p {
                Ptr::Ar(n) => i64::from(t.snap.ar[usize::from(n & 7)]),
                Ptr::Cdp => i64::from(t.snap.cdp),
            };
            if !t.member_wrote(f) && start.is_none_or(|(b, _)| !t.member_wrote(b)) {
                t.b.rollback(&cp);
                t.bundle.pending.truncate(pend);
                if t.b.check_at_entry(f, snap) && start.is_none_or(|(b, at)| t.b.check_at_entry(b, at)) {
                    let g2 = stage(t, p, m, size, circ)?;
                    if let Val::C(off) = g2.offset
                        && off < i64::from(MMR_END)
                    {
                        // the page as the access reads it (the CDP-page tripwire's check)
                        let pg = page(t, p)?;
                        if mmr_in(t, pg)? {
                            return Ok((Some(g2), tag(off)));
                        }
                    }
                }
                // not an MMR at the snapshot either: the plain path (the page formed again: the rollback took its
                // variables)
                t.b.rollback(&cp);
                t.bundle.pending.truncate(pend);
                let g = stage(t, p, m, size, circ)?;
                let pg = page(t, p)?;
                let a = plain(t, pg, g.offset)?;
                return Ok((Some(g), a));
            }
        }
        _ => {}
    }
    let a = plain(t, pg, g.offset)?;
    Ok((Some(g), a))
}

/// A data address for an operand of `size`: a word may lie in another page ([`Tx::data_far`]); a long word only in
/// the internal RAM (its second half's address is formed from the first's), but for a `dbl(Lmem)` read and a long move,
/// which take both words in one access (`rows::lword`, [`Tx::long_far`]).
fn data_sized(t: &mut Tx, page: Val, off: Val, size: Size) -> Translated<Val> {
    match size {
        Size::Word => t.data_far(page, off),
        Size::Long if t.long_far => t.data_far(page, off),
        Size::Long => t.data(page, off),
    }
}

/// Whether a member of a soft-dual packet may reach another page's word ([`BusRules::WORD_BESIDE_READ`]).
fn far_in_packets(t: &Tx) -> bool {
    t.opts.bus.has(BusRules::WORD_BESIDE_READ)
}

/// Whether a soft-dual member's word lies in a page the block knows to be outside the internal RAM, where it may be.
pub(super) fn packet_far<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<bool> {
    let Some(code) = o.dual_code().filter(|_| far_in_packets(t)) else {
        return Ok(false);
    };
    let pg = page(t, dual_ptr(code).0)?;
    Ok(t.page_outside(pg).is_some())
}

/// The bit number of a register-bit operand (`Baddr`, `ea::baddr`) for a bit (`Size::Word`) or a bit pair
/// (`Size::Long`): `@bitoffset` itself, or the pointer's offset, the pointer modified.
///
/// # Errors
/// A qualifier or an absolute operand (the interpreter stops).
pub(super) fn baddr<B: C55xBus>(t: &mut Tx, o: &Op<B>, size: Size) -> Translated<Val> {
    use ngfxe_isa_c55x::table::Qual;
    let q = o.insn.quals();
    if q.has(Qual::Mmap) || q.has(Qual::PortRead) || q.has(Qual::PortWrite) {
        return Err(no("a qualifier on a register-bit operand (the interpreter stops)"));
    }
    let (p, m) = if let Some(code) = o.dual_code() {
        dual_ptr(code)
    } else {
        let (Some(form), Some((_, ext))) = (o.mem_form(), o.mem()) else {
            return Err(no("no memory operand"));
        };
        if let MemMode::Direct(d) = form {
            return Ok(Val::C(i64::from(d)));
        }
        form_ptr(t, form, ext as u16)?.ok_or(no("an absolute operand for a register bit (the interpreter stops)"))?
    };
    let circ = circular(t, qcirc(o)?, p)?;
    let g = stage(t, p, m, size, circ)?;
    if let Some(u) = g.update {
        t.wr_ad(ptr_field(p), u);
    }
    Ok(g.offset)
}

/// The 23-bit data address of the single operand, nothing accessed (`ea::address`: revision 2's `AMAR Smem, XAdst` and
/// `AMOV k23, XAdst`): (its page, its offset).
///
/// # Errors
/// A qualifier that moves the operand elsewhere, or a mode that modifies the pointer (the interpreter stops).
pub(super) fn address<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<(Val, Val)> {
    use ngfxe_isa_c55x::table::Qual;
    let q = o.insn.quals();
    if q.has(Qual::Mmap) || q.has(Qual::PortRead) || q.has(Qual::PortWrite) {
        return Err(no("an address taken of an operand under a qualifier"));
    }
    // a soft-dual member's: its dual operand; one that forms an MMR's address raises the bus error or stops, which the
    // interpreter does
    if let Some(code) = o.dual_code() {
        let (p, m) = dual_ptr(code);
        let (page, off) = pointer_address(t, o, p, m)?;
        if matches!(page, Val::C(p) if p != 0) {
            return Ok((page, off));
        }
        let past = t.b.geu(off, Val::C(i64::from(MMR_END)));
        let other = t.b.ne(page, Val::C(0));
        let ok = t.b.or(past, other);
        t.guard(ok)?;
        return Ok((page, off));
    }
    let (Some(form), Some((_, ext))) = (o.mem_form(), o.mem()) else {
        return Err(no("no memory operand"));
    };
    match form {
        MemMode::Direct(d) => {
            let (page, base) = if t.mode(Mode::Cpl)? {
                (Field::SPH, Field::SP)
            } else {
                (Field::DPH, Field::DP)
            };
            let (page, base) = (t.rd_ad(page), t.rd_ad(base));
            let off = t.b.add(base, Val::C(i64::from(d)));
            Ok((page, t.b.zext(off, 16)))
        }
        MemMode::Abs16 => Ok((t.rd_ad(Field::DPH), Val::C(i64::from(ext as u16)))),
        MemMode::Abs23 => Ok((Val::C(i64::from(ext >> 16 & 0x7F)), Val::C(i64::from(ext & 0xFFFF)))),
        MemMode::Port16 => Err(no(
            "an I/O operand where the row takes a data address (the interpreter stops)",
        )),
        MemMode::Cdp(_) | MemMode::Ar { .. } => {
            let (p, m) = form_ptr(t, form, ext as u16)?.ok_or(no("an indirect operand without its pointer"))?;
            pointer_address(t, o, p, m)
        }
    }
}

/// The address pointer `p` forms under `m` for [`address`]: (its page, its offset).
///
/// # Errors
/// A mode that modifies the pointer (the interpreter stops).
fn pointer_address<B: C55xBus>(t: &mut Tx, o: &Op<B>, p: Ptr, m: Modifier) -> Translated<(Val, Val)> {
    let circ = circular(t, qcirc(o)?, p)?;
    let g = stage(t, p, m, Size::Word, circ)?;
    if g.update.is_some() {
        return Err(no(
            "a pointer modification where the row takes an address only (the interpreter stops)",
        ));
    }
    Ok((page(t, p)?, g.offset))
}

/// `AMAR Smem`: the pointer modification alone (no access, no fast-path check).
pub(super) fn modify<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<()> {
    {
        use ngfxe_isa_c55x::table::Qual;
        let q = o.insn.quals();
        if q.has(Qual::PortRead) || q.has(Qual::PortWrite) {
            return Err(no("a port qualifier on a modification alone"));
        }
    }
    // a soft-dual member: its dual operand stands for its operand byte (`L3-SD-MAR`'s AMAR), as `ea::single` reads it
    if let Some(code) = o.dual_code() {
        let (p, m) = dual_ptr(code);
        let circ = circular(t, qcirc(o)?, p)?;
        let g = stage(t, p, m, Size::Word, circ)?;
        if let Some(u) = g.update {
            t.wr_ad(ptr_field(p), u);
        }
        return Ok(());
    }
    let (Some(form), Some((_, ext))) = (o.mem_form(), o.mem()) else {
        return Err(no("no memory operand"));
    };
    let Some((p, m)) = form_ptr(t, form, ext as u16)? else {
        return Ok(());
    };
    let circ = circular(t, qcirc(o)?, p)?;
    let g = stage(t, p, m, Size::Word, circ)?;
    if let Some(u) = g.update {
        let f = ptr_field(p);
        t.wr_ad(f, u);
    }
    Ok(())
}

/// `AMAR Xmem, Ymem, Cmem`: the three pointers' modifications alone, each formed before any moves (`ea::modify3`).
///
/// # Errors
/// A qualifier but `.CR` and `.LR`.
pub(super) fn modify3<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<()> {
    use ngfxe_isa_c55x::table::Qual;
    let q = o.insn.quals();
    if q.has(Qual::Mmap) || q.has(Qual::PortRead) || q.has(Qual::PortWrite) {
        return Err(no("three pointers moved under a qualifier"));
    }
    let qc = qcirc(o)?;
    let dual = |t: &mut Tx, code: u32| {
        let p = Ptr::Ar(((code >> 3) & 7) as u8);
        let circ = circular(t, qc, p)?;
        stage(t, p, dual_modifier(code), Size::Word, circ)
    };
    let (gx, gy) = (dual(t, o.f(b'm'))?, dual(t, o.f(b'n'))?);
    let cc = circular(t, qc, Ptr::Cdp)?;
    let gc = stage(t, Ptr::Cdp, cmem_modifier(o.f(b'c')), Size::Word, cc)?;
    commit2(t, gx, gy)?;
    if let Some(u) = gc.update {
        t.wr_ad(Field::CDP, u);
    }
    Ok(())
}

/// Makes two stages' updates (`commit_lanes`/`commit_two`): one pointer updated twice stops unless it is an AR updated
/// to one value (`L3-DUAL-ONE-MOD`, `R2-DUAL-ONE-MOD`), guarded when the values are not known.
fn commit2(t: &mut Tx, a: Stage, b: Stage) -> Translated<()> {
    if let (Some(u), Some(v)) = (a.update, b.update)
        && a.ptr == b.ptr
    {
        if a.ptr == Ptr::Cdp {
            return Err(no("CDP updated twice"));
        }
        let same = t.b.eq(u, v);
        t.guard(same)?;
    }
    for g in [a, b] {
        if let Some(u) = g.update {
            let f = ptr_field(g.ptr);
            t.wr_ad(f, u);
        }
    }
    Ok(())
}

/// Which dual operands the row's `port()` qualifiers move to the I/O space (`ea::dual_io`): (`Xmem`, `Ymem`).
fn dual_io<B: C55xBus>(o: &Op<B>, size: Size) -> Translated<(bool, bool)> {
    use ngfxe_isa_c55x::table::Qual;
    let q = o.insn.quals();
    let (qr, qw) = (q.has(Qual::PortRead), q.has(Qual::PortWrite));
    if q.has(Qual::Mmap) {
        return Err(no("mmap() on a dual operand (the interpreter stops)"));
    }
    if !(qr || qw) {
        return Ok((false, false));
    }
    if size == Size::Long {
        return Err(no("port() on a long dual operand (the interpreter stops)"));
    }
    let k = dual_kind(o.row);
    let xio = qr && matches!(k, Dual::Read | Dual::Move);
    let yio = qw && matches!(k, Dual::Write | Dual::Move);
    if (qr && !xio) || (qw && !yio) {
        return Err(no("a port() qualifier no dual operand takes (the interpreter stops)"));
    }
    Ok((xio, yio))
}

/// A dual operand's address: the I/O space's port (the pointer's offset, `place_lane`) or a fast-path data word.
fn dual_place(t: &mut Tx, p: Ptr, g: &Stage, io: bool) -> Translated<Val> {
    if io {
        // the dual operands' accesses name no qualifier direction (`ea::dual`: `set_port(None)`)
        return t.io_addr(g.offset, 0);
    }
    let pg = page(t, p)?;
    t.data(pg, g.offset)
}

/// The dual operands' stages and addresses (`Xmem`, `Ymem`), both formed before either pointer moves.
fn dual_xy<B: C55xBus>(t: &mut Tx, o: &Op<B>, size: Size) -> Translated<(Stage, Val, Stage, Val)> {
    let (xio, yio) = dual_io(o, size)?;
    let k = dual_kind(o.row);
    let (fx, fy) = (o.f(b'm'), o.f(b'n'));
    let (px, py) = (Ptr::Ar(((fx >> 3) & 7) as u8), Ptr::Ar(((fy >> 3) & 7) as u8));
    let cx = circular(t, qcirc(o)?, px)?;
    let mx = matches!(k, Dual::Read | Dual::Move);
    let (gx, ax) = dual_operand(t, px, dual_modifier(fx), size, cx, xio, mx)?;
    let cy = circular(t, qcirc(o)?, py)?;
    let my = matches!(k, Dual::Write | Dual::Move);
    let (gy, ay) = dual_operand(t, py, dual_modifier(fy), size, cy, yio, my)?;
    Ok((gx, ax, gy, ay))
}

/// The dual operands' addresses (`Xmem`, `Ymem`), both formed before either pointer moves; the updates made.
pub(super) fn dual<B: C55xBus>(t: &mut Tx, o: &Op<B>, size: Size) -> Translated<(Val, Val)> {
    let (gx, ax, gy, ay) = dual_xy(t, o, size)?;
    commit2(t, gx, gy)?;
    Ok((ax, ay))
}

/// A dual operand's stage and address: the I/O space's port, an MMR where the row's bus reaches the MMRs (`mmr`,
/// `ea::dual_buses`: not a dual read's `Ymem` or a dual write's `Xmem`), else a fast-path data word.
fn dual_operand(
    t: &mut Tx,
    p: Ptr,
    m: Modifier,
    size: Size,
    circ: bool,
    io: bool,
    mmr: bool,
) -> Translated<(Stage, Val)> {
    if io {
        let g = stage(t, p, m, size, circ)?;
        let a = dual_place(t, p, &g, true)?;
        return Ok((g, a));
    }
    if mmr {
        let (g, a) = indirect(t, p, m, size, circ)?;
        return Ok((g.ok_or(no("an indirect operand without its stage"))?, a));
    }
    let g = stage(t, p, m, size, circ)?;
    let pg = page(t, p)?;
    let a = data_sized(t, pg, g.offset, size)?;
    Ok((g, a))
}

/// The dual operands and the coefficient (`Xmem`, `Ymem`, `Cmem`), all formed before any pointer moves.
pub(super) fn dual_cmem<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<(Val, Val, Val)> {
    let (gx, ax, gy, ay) = dual_xy(t, o, Size::Word)?;
    let cc = circular(t, qcirc(o)?, Ptr::Cdp)?;
    let gc = stage(t, Ptr::Cdp, cmem_modifier(o.f(b'c')), Size::Word, cc)?;
    let pgc = page(t, Ptr::Cdp)?;
    let ac = t.data(pgc, gc.offset)?;
    // commit_three: X and Y may share an AR (one value); C is CDP
    commit2(t, gx, gy)?;
    if let Some(u) = gc.update {
        t.wr_ad(Field::CDP, u);
    }
    Ok((ax, ay, ac))
}

/// The single operand and the coefficient (`Smem, Cmem`, `ea::smem_cmem`): both formed from the registers before the
/// instruction, then both pointers moved (one of CDP twice: untranslatable).
pub(super) fn smem_cmem<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<(Val, Val)> {
    let (gs, a) = locate(t, o, Size::Word)?;
    let cc = circular(t, qcirc(o)?, Ptr::Cdp)?;
    let gc = stage(t, Ptr::Cdp, cmem_modifier(o.f(b'c')), Size::Word, cc)?;
    let pgc = page(t, Ptr::Cdp)?;
    let ac = t.data(pgc, gc.offset)?;
    match gs {
        Some(gs) => commit2(t, gs, gc)?,
        None => {
            if let Some(u) = gc.update {
                t.wr_ad(Field::CDP, u);
            }
        }
    }
    Ok((a, ac))
}

/// A soft-dual member's address-phase updates (`ea::dual_updates`): its dual operand's pointer and, beside a `Cmem`,
/// CDP, from the registers before the packet; nothing accessed.
pub(super) fn dual_updates<B: C55xBus>(t: &mut Tx, o: &Op<B>, long: bool) -> Translated<Vec<(Field, Val)>> {
    let Some(code) = o.dual_code() else {
        return Ok(Vec::new());
    };
    let size = if long { Size::Long } else { Size::Word };
    let (p, m) = dual_ptr(code);
    let circ = circular(t, qcirc(o)?, p)?;
    let g = stage(t, p, m, size, circ)?;
    let mut out = Vec::new();
    if let Some(u) = g.update {
        out.push((ptr_field(p), u));
    }
    if o.has(b'c') {
        let cc = circular(t, qcirc(o)?, Ptr::Cdp)?;
        let gc = stage(t, Ptr::Cdp, cmem_modifier(o.f(b'c')), size, cc)?;
        if let Some(u) = gc.update {
            out.push((Field::CDP, u));
        }
    }
    Ok(out)
}
