// SPDX-License-Identifier: MPL-2.0

//! Conditional execution: `XCC` and `XCCPART` (SPRU374G pp. 5-507 to 5-513; SPRU371F Figure 1-7 and Table 1-4)
//! \[C:doc unless tagged\].
//!
//! `XCC cond` controls its conditional instruction(s) from the address phase on: when the condition is false they are
//! not read at all. `XCCPART cond` controls them from the execute phase on: when false, only their address phase runs,
//! their memory operands' pointer modifications (the page's example 2: `AR2` incremented) and the instructions that
//! execute wholly in the address phase ([`super::rows::AD_PHASE`]). Neither may control a program-control instruction
//! (the page's list: the branches, calls, returns, repeats, `IDLE`, `INTR`/`TRAP`/`RESET`, `XCC` itself); the core
//! stops there.
//!
//! Which instruction is conditional depends on the opcode, which "the assembler selects … depending on the instruction
//! position in a paralleled pair" (the pages name five uses and no opcode for any; the delta register's `L3-XCC-9E`
//! and `L3-XCC-9F` settle them):
//!
//! | Head | Position | Conditional | Tag |
//! |---|---|---|---|
//! | `0x96` alone | a bundle of its own | the next bundle (an instruction or a pair) | \[C:doc\]: form "executed alone"; on every build the instruction after a `0x96` is never one it could not control |
//! | `0x96` first of a pair | its partner carries the E bit | unknown | \[U\]: no build has one; the core stops |
//! | `0x9E` | the second of a pair with the instruction before it (the decoder marks it, [`ngfxe_isa_c55x::Insn::pairs_with_previous`]) | that instruction | \[D\] (`L3-XCC-9E`): the placement "paralleled with" its conditional instruction, stored after it. On every build the instruction before a `0x9E` is never a program-control one and makes a legal pair with it, while the one after it is 505 times on 04.08 a branch, call, return, repeat or `XCC`, which no `XCC` may control |
//! | `0x9F` | the second of a pair with the instruction before it (the decoder marks it too), which runs whatever the condition | the next bundle (an instruction or a pair), as a standalone `0x96`'s | \[D\] (`L3-XCC-9F`): the uses "with a previous instruction" and "with a previous instruction and two paralleled instructions" (pp. 5-509, 5-512). On the TIKU build the instruction before each `0x9F` makes a legal pair with it, and at seven of fifteen sites the one after it is itself an enable-bit pair, which no pair with the `0x9F` could also hold; a run-length loop needs the condition read on the registers before the pair |
//!
//! A standalone `XCC`'s verdict waits for the next bundle ([`crate::regs::FlowState::xcc`]); no interrupt is taken
//! between them \[S: the pipeline holds the pair of them\]. A `0x9F`'s verdict, taken in the gate on the registers the
//! pair starts from (as a `0x9E`'s is), waits the same way.

use crate::Exec;
use crate::bus::C55xBus;
use crate::exec::View;
use crate::fault::Fault;
use crate::predecode::{Bundle, Op};
use crate::stop::Stop;
use crate::unit::cond::{self, Cond};
use crate::unit::ea;

use super::rows;

/// What a conditional execution does to its instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Verdict {
    /// It runs.
    Run = 1,
    /// It does not run (`XCC`, false).
    Skip = 2,
    /// Only its address phase runs (`XCCPART`, false).
    Address = 3,
}

/// Whether `o` is an `XCC`/`XCCPART` row (heads `0x96`, `0x9E`, `0x9F`: every row with these heads is one).
#[must_use]
pub(crate) fn is_xcc<B: C55xBus>(o: &Op<B>) -> bool {
    matches!(o.insn.head(), 0x96 | 0x9E | 0x9F) && o.insn.known().is_some()
}

/// Whether `o` is the `XCCPART` form (the second byte's top bit).
pub(crate) fn is_part<B: C55xBus>(o: &Op<B>) -> bool {
    (o.insn.word >> 55) & 1 == 1
}

/// Evaluates `o`'s condition (once: an overflow test clears its ACOVx).
fn verdict<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<Verdict, Stop> {
    Ok(if cond::eval(x, o.f(b'C'))? {
        Verdict::Run
    } else if is_part(o) {
        Verdict::Address
    } else {
        Verdict::Skip
    })
}

/// The pair reads the condition before either member runs. An XCCPART overflow test writes in
/// the execute phase, so a load of the status register by its partner still sees the old flag
/// (SPRU371F Table 1-4, SPRU375G Table 1-3).
fn paired_verdict<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<Verdict, Stop> {
    if is_part(o)
        && let Cond::Overflow(n, neg) = Cond::decode(o.f(b'C'))
    {
        return Ok(if x.mode(crate::status::Mode::acov(n)) != neg {
            Verdict::Run
        } else {
            Verdict::Address
        });
    }
    verdict(x, o)
}

/// The status bit (register, mask) a paired `0x9E` or `0x9F` `XCCPART`'s `overflow(ACx)` test clears in the execute
/// phase ("When this condition is used, the corresponding ACOVx is cleared to 0", SPRU375G Table 1-3; the D-unit form
/// tests in the execute phase, the `XCC` form in the address phase, SPRU371F Table 1-4) \[C:doc\]. `None` otherwise.
pub(crate) fn overflow_clear<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, o: &Op<B>) -> Option<(u8, u16)> {
    if !(matches!(o.insn.head(), 0x9E | 0x9F) && is_xcc(o) && is_part(o)) {
        return None;
    }
    let Cond::Overflow(n, _) = Cond::decode(o.f(b'C')) else {
        return None;
    };
    match x.place(crate::status::Mode::acov(n)) {
        crate::status::Place::At { reg, bit } => Some((reg, 1 << bit)),
        crate::status::Place::Fixed(_) => None,
    }
}

fn controls<B: C55xBus>(o: &Op<B>) -> Result<(), Stop> {
    if rows::has(o.row, rows::CONTROL) {
        return Err(Stop::Invalid(
            "XCC or XCCPART controlling a program-control instruction (SPRU374G p. 5-507)",
        ));
    }
    Ok(())
}

/// Applies `v` to `o` before the bundle runs: whether `o` itself runs.
fn apply<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, v: Verdict) -> Result<bool, Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    controls(o)?;
    match v {
        Verdict::Run => Ok(true),
        Verdict::Skip => Ok(false),
        Verdict::Address => {
            address_only(x, o)?;
            Ok(false)
        }
    }
}

/// Both members read the registers at the start of the pair, even when the execute phase is cancelled.
/// Only a soft-dual packet can merge two equal pointer updates (`L3-SD-FAMILY`, `L3-DUAL-ONE-MOD`).
///
/// # Errors
/// A member's address-generation stop; a register both write in the address phase.
pub(crate) fn pair_address_only<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    a: &Op<B>,
    b: &Op<B>,
    soft: bool,
) -> Result<(), Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    x.begin_pair();
    x.member(0, a.pc, View::Start, View::PairStart);
    address_only(x, a)?;
    let ca = x.changed(0);
    x.member(1, b.pc, View::Start, View::PairStart);
    address_only(x, b)?;
    let cb = x.changed(1);
    if soft && a.dual.is_some() && b.dual.is_some() {
        x.one_mod_across();
    }
    let pa = x.phases(0, true, ca);
    let pb = x.phases(1, true, cb);
    if pa.meet(&pb) {
        return Err(Stop::Invalid(
            "one register written twice in one pipeline phase (SPRU374G §2.2)",
        ));
    }
    x.end_pair()
}

/// The address phase of `o` alone: an instruction wholly in that phase runs; otherwise a push or pop moves SP (SPRU371F
/// Figure 1-7: "SP during pushes and pops" is read and modified in the address phase) and the memory operands' pointers
/// are modified (a long word's by 2, [`ea::address_phase`]). Nothing else happens.
///
/// # Errors
/// The address generation's stops.
pub(crate) fn address_only<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    let f = rows::flags(o.row);
    if rows::address_phase_only(o) {
        return crate::exec::RunOp::run_op(x, o);
    }
    let s = o.row().syntax;
    let (push, pop) = (s.starts_with("PSH "), s.starts_with("POP "));
    if push || pop {
        // two words for a pair of operands or a long word: PSH src1, src2; PSH dbl(...); PSH src, Smem
        let words: i16 = if s.contains("dbl(") || s.contains(", ") { 2 } else { 1 };
        x.move_sp(if push { -words } else { words });
    } else if s.starts_with("PSHBOTH") || s.starts_with("POPBOTH") {
        // one word on or off each stack, SP and SSP both whatever the configuration (pp. 5-372, 5-362)
        let d: u16 = if s.starts_with("PSHBOTH") { 0xFFFF } else { 1 };
        let (sp, ssp) = (x.live().sp(), x.live().ssp());
        x.put_sp(sp.wrapping_add(d));
        x.put_ssp(ssp.wrapping_add(d));
    }
    if o.has_xy() || o.has_c() {
        return ea::address_phase(x, o, f & rows::LONG != 0);
    }
    // a soft-dual member: its dual operand's modification, nothing accessed
    if o.dual.is_some() {
        return ea::dual_address_only(x, o, f & rows::LONG != 0);
    }
    // a register-bit operand (`Baddr`, SPRU371F §6.8) steps its pointer as the bit operation does, by 2 for BTSTP's
    // bit pair
    if ["BSET {M}", "BCLR {M}", "BNOT {M}", "BTST {M}"]
        .iter()
        .any(|p| s.starts_with(p))
    {
        ea::baddr(x, o, ea::Size::Word)?;
        return Ok(());
    }
    if s.starts_with("BTSTP {M}") {
        ea::baddr(x, o, ea::Size::Long)?;
        return Ok(());
    }
    if o.mem().is_some() {
        if f & rows::LONG != 0 {
            ea::lmem(x, o)?;
        } else {
            ea::smem(x, o)?;
        }
    }
    Ok(())
}

/// The P unit's gate for conditional execution: whether each half of the bundle runs. `run` is what the repeats
/// decided.
///
/// # Errors
/// A conditional instruction that is a program-control one; a `0x96` form paired by an enable bit; a `0x9F` form paired
/// with an `XCC` or a program-control instruction.
pub(crate) fn gate<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    bundle: &Bundle<B>,
    run: (bool, bool),
) -> Result<(bool, bool), Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    // no `XCC` in the bundle and no verdict pending: every test below passes ([`Bundle::xcc`])
    if !bundle.xcc && x.r().xcc() == 0 {
        return Ok(run);
    }
    let a = &bundle.a;
    // a standalone XCC's verdict on this bundle
    let pending = x.r().xcc();
    if pending != 0 {
        x.put_xcc(0);
        let v = match pending {
            1 => Verdict::Run,
            2 => Verdict::Skip,
            _ => Verdict::Address,
        };
        // XCCPART leaves the whole address phase intact, including the pair's conflict checks.
        if let (Some(b), Verdict::Address) = (bundle.b(), v) {
            controls(a)?;
            controls(b)?;
            pair_address_only(x, a, b, bundle.soft_dual().is_some())?;
            return Ok((false, false));
        }
        let ra = apply(x, a, v)?;
        let rb = match bundle.b() {
            Some(b) => apply(x, b, v)?,
            None => true,
        };
        return Ok((run.0 && ra, run.1 && rb));
    }
    match bundle.b() {
        // the 0x9E second half conditions the first
        Some(b) if b.insn.head() == 0x9E && is_xcc(b) => {
            let v = paired_verdict(x, b)?;
            let ra = apply(x, a, v)?;
            Ok((run.0 && ra, run.1))
        }
        // a 0x9F second half decides for the bundle after the pair, as a standalone 0x96 does: its condition on the
        // registers the pair starts from, its partner running whatever the condition (`L3-XCC-9F`)
        Some(b) if b.insn.head() == 0x9F && is_xcc(b) => {
            if is_xcc(a) || rows::has(a.row, rows::CONTROL) {
                return Err(Stop::Invalid(
                    "XCC/XCCPART with head 9Fh paired with an XCC or a program-control instruction: no use pairs them \
                     (SPRU374G pp. 5-508 to 5-512)",
                ));
            }
            if x.fault(Fault::Xcc9fPartner) {
                let v = paired_verdict(x, b)?;
                let ra = apply(x, a, v)?;
                return Ok((run.0 && ra, run.1));
            }
            if !x.fault(Fault::Xcc9fLate) {
                let v = paired_verdict(x, b)?;
                x.put_xcc(v as u8);
            }
            Ok(run)
        }
        // a 0x96 first half paired by its partner's enable bit: no build has one, and its placement is unknown
        Some(_) if a.insn.head() == 0x96 && is_xcc(a) => Err(Stop::Invalid(
            "XCC/XCCPART with head 96h as the first of an enable-bit pair: the placement is unknown [U] (L3-XCC-9E)",
        )),
        // a 0x9E entered on its own (a branch into the middle of its pair; the frame trips) conditions nothing [S]
        _ => Ok(run),
    }
}

/// `XCC cond`, `XCCPART cond` (p. 5-508, p. 5-511): a standalone `0x96` notes its verdict for the next bundle, and so
/// does a `0x9F` entered on its own (a branch into its pair) \[S\]; a lone `0x9E` evaluates its condition for its side
/// effect (an overflow test clears ACOVx). In a pair, the gate decides.
pub(crate) fn row<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let alone = x.bundle_pc() == o.pc && x.next() == o.pc.wrapping_add(o.size());
    match o.insn.head() {
        0x96 | 0x9F if alone => {
            let v = verdict(x, o)?;
            x.put_xcc(v as u8);
            Ok(())
        }
        0x9E if alone => cond::eval(x, o.f(b'C')).map(|_| ()),
        0x9E | 0x9F if is_part(o) => {
            if !(o.insn.head() == 0x9F && x.fault(Fault::Xcc9fLate))
                && let Cond::Overflow(n, _) = Cond::decode(o.f(b'C'))
            {
                x.set_mode(crate::status::Mode::acov(n), false);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// [`Fault::Xcc9fLate`]'s reading, after a bundle ran: a `0x9F` second half's condition read on the registers its pair
/// left, its verdict then left for the next bundle. Nothing without the fault.
///
/// # Errors
/// The condition's stops.
pub(crate) fn late<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), Stop> {
    if x.fault(Fault::Xcc9fLate)
        && let Some(b) = bundle.b().filter(|b| b.insn.head() == 0x9F && is_xcc(b))
    {
        let v = verdict(x, b)?;
        x.put_xcc(v as u8);
    }
    Ok(())
}
