// SPDX-License-Identifier: MPL-2.0

//! The repeats (SPRU374G pp. 5-389 to 5-412; SPRU371F §2.7.1, §2.9, §2.10.2.2) \[C:doc unless tagged\].
//!
//! The loop context is kept in CFCT's form ([`crate::Regs::loop_ctx`]; layout and levels in [`crate::regs::loop_ctx`],
//! Table 2-11). Calls and interrupts save and clear it and returns restore it, so a repeat is interruptible and a
//! subroutine may use level 0 itself.
//!
//! A single repeat (`RPT k8/k16/CSR`, `RPTADD`, `RPTSUB`, `RPTCC`) loads RPTC and sets [`SINGLE`]; the next bundle (an
//! instruction or a pair) runs RPTC + 1 times, RPTC decremented after each run until 0 ends the repeat. The manual
//! decrements it in the decode phase instead; the two differ only when RPTC is read inside the repeat, which the pages
//! forbid \[S\]. `RPTADD`/`RPTSUB` wrap CSR at 16 bits: the pages say "affected by none", so SATA does not saturate
//! \[S\]. An instruction Table 1-4 says cannot be repeated stops as it is about to be.
//!
//! `RPTCC k8, cond` (p. 5-408) loads RPTC(15–8) with the condition and RPTC(7–0) with k8, and tests the condition
//! before each iteration. When it fails, the iteration and those already in the pipeline do their address phase (CSR
//! of them after the failing one, CSR = min(4, iterations left), the page's table), the failing one its stores to
//! memory too (p. 5-409, [`failing_iteration`]), and RPTC(7–0) reads the iterations not performed (8 bits: `k8` = 255
//! failing at once reads 0 \[S\]). When it never fails, RPTC(7–0) and CSR read 0 at the end. RPTC(15–8) keeps the
//! condition code either way: "untouched during the instruction execution" (p. 5-408). p. 5-410's example, which shows
//! RPTC = 0000h after, contradicts its own page, as the worked examples' erratum `E374-5-410b` records.
//!
//! A block repeat (`RPTB`, `RPTBLOCAL`, p. 5-397) sets RSAx to the bundle after this one and REAx to that address plus
//! the unsigned label: the start of the loop's last bundle \[D: on every build the instruction after the bundle at REA
//! is the target of a branch from outside the loop in 54 of 183 loops on 04.08 (37 of 156 on 03.10), REA itself in
//! none: the guards that skip a loop jump past its last bundle\]. With C54CM = 0 the first active loop is level 0 and
//! one inside it level 1 (BRC1 ← BRS1); a third level stops. At the start of a level's last bundle (the address phase
//! of its last instruction), BRCx is decremented if it is not 0 and the loop goes back to RSAx after the bundle; at 0
//! the level ends there. When a level-1 loop ends on the bundle that also ends level 0, level 0's decision is taken
//! there too \[S\]. Reaching level 0's last bundle while level 1 is active and not ending there stops \[U\]: such
//! loops do not nest (a restored context, a rewritten REA1). A flow change leaves every level whose `[RSA, REA]` it
//! lands outside (p. 5-397: a block repeat "can only be cleared by branching to a destination address outside" it);
//! one that lands inside level 1's and outside level 0's stops \[U\].
//!
//! With C54CM = 1 (p. 5-406) block repeats use level 0 only, and a branch out of the loop does not end it (the C54x's
//! convention). BRAF says whether a loop is active. The instruction sets it; a far branch or call, software, a
//! software write of 0 to BRC0, and the loop's last instruction with BRC0 at 0 clear it (found at 0, the loop ending,
//! or decremented to 0, its last iteration still to run: "BRC0 is decremented to 0. BRAF is automatically cleared one
//! cycle later", SPRU371F §2.10.2.2). The loop decides on BRAF and BRC0 as its last instruction begins; the clear lands
//! before that instruction reads its operands (one cycle after its decode, §2.10.2.2) and before its writes.
//!
//! A local loop (`RPTBLOCAL`) runs from the instruction buffer queue. Its code must fit the 64-byte, 4-byte-aligned
//! queue ([`local_fits`]), else the core stops: the loop has no local form (the firmware's longest body is 50 bytes).
//! The only flow change allowed inside it is a branch forward within it (p. 5-399); anything else stops. A data write
//! into the queue it runs from trips [`crate::Trip::FetchedWindowWrite`].
//!
//! What cannot end a loop: `RPT`, `RPTCC`, `RPTADD`, `RPTSUB` and a standalone `XCC` (p. 5-399) stop there. So does a
//! call or a software interrupt as a loop's last instruction, whose saved return the manuals leave open \[U\].

use ngfxe_isa_c55x::decode::{MAX_LEN, Rows, decode_with};
use ngfxe_isa_c55x::table::Flow;

use crate::bus::C55xBus;
use crate::exec::{Exec, Seen, View};
use crate::fault::Fault;
use crate::predecode::{Bundle, Op};
use crate::regs::loop_ctx::{BLOCK, COND, Kind, Levels, SINGLE};
use crate::regs::{PROG_MASK, Reg};
use crate::status::Mode;
use crate::stop::Stop;
use crate::unit::cond;

use super::{rows, xcc};

/// [`crate::regs::FlowState::loop_back`] with C54CM = 1, next to bit 0 (the loop's last bundle is running): the loop
/// goes back after it, as decided when the bundle began (BRAF may read 0 by then).
pub(crate) const C54_GOES_ON: u8 = 2;

/// A loop context that comes back from the stacks or CFCT: bits 5–4 (reserved) dropped \[S\], its block code one of
/// Table 2-11's, bit 6 only with bit 7.
///
/// # Errors
/// [`Stop::Invalid`] for a context no core saves.
pub(crate) fn restored(ctx: u8) -> Result<u8, Stop> {
    Levels::of(ctx)?;
    if ctx & COND != 0 && ctx & SINGLE == 0 {
        return Err(Stop::Invalid(
            "a loop context marking a conditional single repeat without a single repeat",
        ));
    }
    Ok(ctx & !0x30)
}

fn set_levels<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, lv: Levels) -> Result<(), Stop> {
    let code = lv.code()?;
    let c = x.live().loop_ctx();
    x.put_loop_ctx((c & !BLOCK) | code);
    Ok(())
}

// ---- the single repeats ------------------------------------------------------------------------------------------

fn single<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, count: u16, cond: u8) -> Result<(), Stop> {
    x.set_up_repeat()?;
    x.put_rptc(count);
    let c = x.live().loop_ctx();
    x.put_loop_ctx((c & !(SINGLE | COND)) | SINGLE | cond);
    x.put_rpt_new(true);
    Ok(())
}

/// `RPT k8` (p. 5-390), `RPT k16`.
pub(crate) fn rpt_k<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    single(x, o.f(b'k') as u16, 0)
}

/// `RPT CSR` (p. 5-392).
pub(crate) fn rpt_csr<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Result<(), Stop> {
    let c = x.r().csr();
    single(x, c, 0)
}

/// `RPTADD CSR, TAx` (p. 5-395): RPTC ← CSR, then CSR ← CSR + TAx.
pub(crate) fn rptadd_reg<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let r = Reg::of(o.f(b'S'));
    if r.is_acc() {
        return Err(Stop::Invalid("RPTADD CSR, TAx names an accumulator"));
    }
    let (csr, v) = (x.r().csr(), x.r().reg16(r));
    single(x, csr, 0)?;
    x.put_csr(csr.wrapping_add(v));
    Ok(())
}

/// `RPTADD CSR, k4` (p. 5-396), `RPTSUB CSR, k4` (p. 5-411).
pub(crate) fn rpt_csr_k<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sub: bool) -> Result<(), Stop> {
    let (csr, k) = (x.r().csr(), o.f(b'k') as u16 & 15);
    single(x, csr, 0)?;
    x.put_csr(if sub { csr.wrapping_sub(k) } else { csr.wrapping_add(k) });
    Ok(())
}

/// `RPTCC k8, cond` (p. 5-408).
pub(crate) fn rptcc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let c = (o.f(b'C') & 0x7F) as u16;
    single(x, c << 8 | (o.f(b'k') as u16 & 0xFF), COND)
}

/// The iterations a single repeat has left after the one about to run (RPTC, or its low byte for `RPTCC`).
fn left<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>) -> u16 {
    let r = x.r();
    if r.loop_ctx() & COND != 0 {
        r.rptc() & 0xFF
    } else {
        r.rptc()
    }
}

/// Before an iteration of a single repeat: an instruction that cannot be repeated stops; `RPTCC`'s condition is
/// tested. Whether the bundle runs, and whether the repeat goes on past it.
pub(crate) fn iteration<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    bundle: &Bundle<B>,
) -> Result<(bool, bool), Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    for o in [Some(&bundle.a), bundle.b()].into_iter().flatten() {
        if rows::nonrepeatable(o.row, &o.insn) {
            return Err(Stop::Invalid(
                "an instruction SPRU374G Table 1-4 says cannot be repeated, under a single repeat",
            ));
        }
    }
    let ctx = x.r().loop_ctx();
    let n = left(x);
    if ctx & COND != 0 {
        let c = u32::from(x.r().rptc() >> 8) & 0x7F;
        if !cond::eval(x, c)? {
            // the failing iteration (its address phase and its stores), then the ones in the pipeline behind it: their
            // address phase only
            let csr = n.min(4);
            failing_iteration(x, bundle)?;
            for _ in 0..csr {
                match (bundle.b(), bundle.soft_dual()) {
                    (Some(b), Some(_)) => xcc::pair_address_only(x, &bundle.a, b, true)?,
                    _ => {
                        xcc::address_only(x, &bundle.a)?;
                        if let Some(b) = bundle.b() {
                            xcc::address_only(x, b)?;
                        }
                    }
                }
            }
            // RPTC(7-0) the iterations not performed, RPTC(15-8) untouched
            let (rptc, ctx) = (x.live().rptc(), x.live().loop_ctx());
            x.put_rptc((rptc & 0xFF00) | ((n + 1) & 0xFF));
            x.put_csr(csr);
            x.put_loop_ctx(ctx & !(SINGLE | COND));
            return Ok((false, false));
        }
    }
    let last = if x.fault(Fault::RepeatCount) { n <= 1 } else { n == 0 };
    Ok((true, !last))
}

/// The iteration whose `RPTCC` condition failed runs its address phase and its stores: "the store-to-memory instruction
/// is only disabled one cycle after the condition is evaluated to be false. Therefore, the store-to-memory instruction
/// is executed once more than other processing instructions updating CPU registers" (p. 5-409) \[C:doc\]. The bundle
/// runs from the registers before it for its memory writes, then the registers end as its address phase leaves them.
/// RPTC and CSR take their exit values after it, so a store of either reads it as the iteration found it \[S: p. 5-409
/// has the structure's exit correct them; the N-version reference's choice too, with its `rptcc_exit_store` knob on by
/// default\].
///
/// # Errors
/// The bundle's own stops.
fn failing_iteration<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), Stop>
where
    for<'x> Exec<'x, B, P>: crate::exec::RunOp<B>,
{
    // the hardware extensions' operations: no code of the A-DSP's runs one under a conditional repeat
    if bundle.holds_copr() {
        return Err(Stop::Copr(
            "a conditional repeat's failing iteration of a hardware-extension bundle: no evidence decides its stores",
        ));
    }
    let before = x.save();
    // a soft-dual packet (the delta register's L3-SD-FAMILY): its one address phase, then the packet as it runs for
    // its stores, the registers left as the address phase alone leaves them
    if let (Some(b), Some(_)) = (bundle.b(), bundle.soft_dual()) {
        xcc::pair_address_only(x, &bundle.a, b, true)?;
        let ad = x.save();
        x.restore(&before);
        crate::exec::run_pair(x, &bundle.a, b, (true, true), true, |x, o, _| crate::cpu::op(x, o))
            .map_err(|(_, s)| s)?;
        // the packet's accesses were made, so a bus error one of them raised stands, as any iteration's does [S]
        let bus_error = x.ymem_mmr.is_some();
        x.restore(&ad);
        if bus_error {
            x.raise_bus_error();
        }
        return Ok(());
    }
    xcc::address_only(x, &bundle.a)?;
    if let Some(b) = bundle.b() {
        xcc::address_only(x, b)?;
    }
    let ad = x.save();
    x.restore(&before);
    let run = |x: &mut Exec<'_, B, P>, o: &Op<B>| -> Result<(), Stop> { crate::exec::RunOp::run_op(x, o) };
    match bundle.b() {
        Some(b) => {
            x.begin_pair();
            x.member(0, bundle.a.pc, View::Live, View::Live);
            run(x, &bundle.a)?;
            x.member(1, b.pc, View::AfterAddress, View::AfterAddress);
            run(x, b)?;
            x.end_pair()?;
        }
        None => run(x, &bundle.a)?,
    }
    x.restore(&ad);
    Ok(())
}

/// After an iteration of a single repeat: the next pc, the bundle again or past it once RPTC is 0.
#[inline]
pub(crate) fn next_iteration<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Option<u32> {
    let n = left(x);
    let last = if x.fault(Fault::RepeatCount) { n <= 1 } else { n == 0 };
    let (ctx, rptc) = (x.live().loop_ctx(), x.live().rptc());
    if last {
        if ctx & COND != 0 {
            // RPTCC's condition never failed: RPTC(7-0) and CSR 0, RPTC(15-8) untouched
            x.put_rptc(rptc & 0xFF00);
            x.put_csr(0);
        }
        x.put_loop_ctx(ctx & !(SINGLE | COND));
        None
    } else {
        x.put_rptc(rptc - 1);
        Some(x.bundle_pc())
    }
}

// ---- the block repeats -------------------------------------------------------------------------------------------

/// `RPTB pmad` (p. 5-405), `RPTBLOCAL pmad` (p. 5-398).
pub(crate) fn rptb<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, kind: Kind) -> Result<(), Stop> {
    x.set_up_repeat()?;
    let start = x.next();
    let end = start.wrapping_add(o.f(b'l')) & PROG_MASK;
    if kind == Kind::Local {
        local_fits(x, start, end)?;
    }
    if x.mode(Mode::C54cm) {
        x.put_rsa(0, start);
        x.put_rea(0, end);
        x.set_mode(Mode::Braf, true);
        return Ok(());
    }
    let (level, lv) = Levels::of(x.r().loop_ctx())?.push(kind)?;
    set_levels(x, lv)?;
    x.put_rsa(level, start);
    x.put_rea(level, end);
    if level == 1 {
        let brs1 = x.live().brs1();
        x.put_brc(1, brs1);
        x.put_brc_seen(1, brs1);
    }
    Ok(())
}

/// Whether the bundle `[lo, hi)` holds the loop's last instruction, which starts at `rea`.
const fn covers(lo: u32, hi: u32, rea: u32) -> bool {
    lo <= rea && rea < hi
}

/// The rules for a loop's last bundle (p. 5-399), before it runs.
fn last_rules<B: C55xBus>(bundle: &Bundle<B>) -> Result<(), Stop> {
    for o in [Some(&bundle.a), bundle.b()].into_iter().flatten() {
        if rows::has(o.row, rows::REPEATS_NEXT) {
            return Err(Stop::Invalid(
                "RPT, RPTCC, RPTADD or RPTSUB as a block-repeat loop's last instruction (p. 5-399)",
            ));
        }
        if matches!(o.row().flow, Flow::Call | Flow::CondCall | Flow::CallInd | Flow::Trap) {
            return Err(Stop::Invalid(
                "a call or a software interrupt as a block-repeat loop's last instruction: the return address the loop saves is undocumented [U]",
            ));
        }
    }
    if bundle.b().is_none() && xcc::is_xcc(&bundle.a) && bundle.a.insn.head() == 0x96 {
        return Err(Stop::Invalid(
            "a standalone XCC or XCCPART as a block-repeat loop's last instruction (p. 5-399)",
        ));
    }
    // a 0x9F decides for the bundle after its pair (`L3-XCC-9F`): "This instruction cannot be used as the last
    // instruction in a repeat loop structure" (pp. 5-509, 5-512)
    if bundle.b().is_some_and(|b| xcc::is_xcc(b) && b.insn.head() == 0x9F) {
        return Err(Stop::Invalid(
            "an XCC or XCCPART with head 9Fh as a block-repeat loop's last instruction (pp. 5-509, 5-512)",
        ));
    }
    Ok(())
}

/// Checks that a local loop's code fits the instruction buffer queue (p. 5-399: "local repeat blocks are limited to 64
/// bytes minus the 0 to 3 bytes of first-instruction misalignment. The 64th byte of the IBQ can only occur in a
/// paralleled instruction"). From `start`'s aligned address, the packet at `end` (the loop's last) must end within 64
/// bytes, on the 64th only as a parallel pair (Figure 5-4's cases (a) to (g) read so \[D\]); a soft-dual packet counts
/// as one (the delta register's `L3-SD-FAMILY` \[D\]). A last packet that does not decode is judged by its first byte
/// \[S\]. The N-version reference applies the same rule.
///
/// # Errors
/// [`Stop::Invalid`] for a loop that does not fit.
fn local_fits<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, start: u32, end: u32) -> Result<(), Stop> {
    let rows = match x.cfg().page {
        crate::config::PageModel::Rev2 => Rows::Rev2,
        crate::config::PageModel::Lead3Mdp => Rows::Lead3,
    };
    let mut buf = [0u8; 2 * MAX_LEN];
    let n = x.fetch_program(end, &mut buf);
    let bytes = &buf[..n];
    let a = decode_with(bytes, rows);
    let (len, pair) = if let Some(p) = a.soft_dual() {
        (u32::from(p.len), true)
    } else if a.known().is_some() {
        let b = decode_with(bytes.get(usize::from(a.len)..).unwrap_or(&[]), rows);
        if b.known().is_some() && b.pairs_with_previous() {
            (u32::from(a.len) + u32::from(b.len), true)
        } else {
            (u32::from(a.len), false)
        }
    } else {
        (1, true)
    };
    let span = end.wrapping_sub(start & !3).wrapping_add(len) & PROG_MASK;
    if span > 64 || (span == 64 && !pair) {
        return Err(Stop::Invalid(
            "an RPTBLOCAL whose code does not fit the 64-byte instruction buffer queue (p. 5-399)",
        ));
    }
    Ok(())
}

#[inline]
fn decrement<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, level: u8) -> bool {
    let c = x.r().brc(level);
    let goes_on = if x.fault(Fault::BlockCount) { c > 1 } else { c != 0 };
    if goes_on {
        x.put_brc(level, c - 1);
        x.put_brc_seen(level, c - 1);
    }
    goes_on
}

/// Before a bundle runs: the decision of each active loop whose last instruction it holds, noted in
/// [`crate::regs::FlowState::loop_back`].
pub(crate) fn loop_end<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), Stop> {
    let (lo, hi) = (bundle.a.pc, bundle.next);
    if x.mode(Mode::C54cm) {
        if !x.mode(Mode::Braf) || !covers(lo, hi, x.r().rea(0)) {
            return Ok(());
        }
        last_rules(bundle)?;
        // "If BRAF = 1 and BRC0 > 0, the CPU decrements BRC0 by 1 and begins the next iteration of the loop. Otherwise,
        // the CPU stops the loop"; BRC0 at 0 now (found there or decremented there) clears BRAF before the bundle reads
        // its operands (SPRU371F §2.10.2.2)
        let goes_on = decrement(x, 0);
        x.put_loop_back(if goes_on { 1 | C54_GOES_ON } else { 1 });
        if !goes_on || x.r().brc(0) == 0 {
            x.set_mode(Mode::Braf, false);
        }
        return Ok(());
    }
    let ctx = x.r().loop_ctx();
    let rea = [x.r().rea(0), x.r().rea(1)];
    // by the bundle's address alone: a bundle that holds neither active level's last instruction decides nothing (the
    // levels as Table 2-11's codes give them; a reserved code goes on to its stop below)
    match ctx & BLOCK {
        0 => return Ok(()),
        2 | 3 if !covers(lo, hi, rea[0]) => return Ok(()),
        7..=9 if !covers(lo, hi, rea[1]) && !covers(lo, hi, rea[0]) => return Ok(()),
        _ => {}
    }
    let mut lv = Levels::of(ctx)?;
    let mut last = 0u8;
    if lv.l1.is_some() && covers(lo, hi, rea[1]) {
        last_rules(bundle)?;
        last |= 2;
        if !decrement(x, 1) {
            lv.l1 = None;
            if covers(lo, hi, rea[0]) {
                last |= 1;
                if !decrement(x, 0) {
                    lv.l0 = None;
                }
            }
        }
    } else if lv.l0.is_some() && covers(lo, hi, rea[0]) {
        // level 0's last bundle with level 1 active and not ending here: the levels do not nest (only a context a
        // return restored, or an REA1 rewritten through its MMR, makes that), and no page says what the loop does \[U\]
        if lv.l1.is_some() {
            return Err(Stop::Invalid(
                "level 0's last instruction with level 1 active and not ending there: loops that do not nest [U]",
            ));
        }
        last_rules(bundle)?;
        last |= 1;
        if !decrement(x, 0) {
            lv.l0 = None;
            lv.l1 = None;
        }
    } else {
        return Ok(());
    }
    x.put_loop_back(last);
    set_levels(x, lv)
}

/// Before a bundle runs inside a local loop: the flow instructions it may hold (p. 5-399). Only the static branches
/// (checked forward within the loop after they run), the single repeats, `XCC`, `RPTBLOCAL`; anything else stops.
pub(crate) fn local_rules<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, bundle: &Bundle<B>) -> Result<(), Stop> {
    if x.r().loop_ctx() & BLOCK == 0 || x.mode(Mode::C54cm) {
        return Ok(());
    }
    let Some((_, Kind::Local)) = Levels::of(x.r().loop_ctx())?.innermost() else {
        return Ok(());
    };
    if stops_in_local(bundle) {
        return Err(Stop::Invalid(
            "a call, a return, an indirect branch or a software interrupt inside a local repeat block (p. 5-399)",
        ));
    }
    Ok(())
}

/// Both the interpreter and the translator reject these transfers while the innermost repeat is local.
/// The core can reach a handler outside the loop while that repeat is still active.
pub(crate) fn stops_in_local<B: C55xBus>(bundle: &Bundle<B>) -> bool {
    [Some(&bundle.a), bundle.b()].into_iter().flatten().any(|o| {
        rows::has(o.row, rows::CONTROL)
            && !(matches!(o.row().flow, Flow::Jump | Flow::CondJump)
                || rows::has(o.row, rows::REPEATS_NEXT)
                || o.row().syntax.starts_with("RPTBLOCAL")
                || xcc::is_xcc(o))
    })
}

/// After a bundle that changed the flow to `t` (from the bundle at `from`): the levels whose loop `t` leaves end;
/// inside a local loop only a forward branch within it is allowed (p. 5-399).
pub(crate) fn leave<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, t: u32, from: u32) -> Result<(), Stop> {
    if x.mode(Mode::C54cm) {
        return Ok(());
    }
    let ctx = x.r().loop_ctx();
    if ctx & BLOCK == 0 {
        return Ok(());
    }
    let mut lv = Levels::of(ctx)?;
    let (rsa, rea) = ([x.r().rsa(0), x.r().rsa(1)], [x.r().rea(0), x.r().rea(1)]);
    let inside = |l: usize| rsa[l] <= t && t <= rea[l];
    if let Some((l, Kind::Local)) = lv.innermost()
        && !(inside(l) && t > from)
    {
        return Err(Stop::Invalid(
            "a branch in a local repeat block that is not forward within it (p. 5-399)",
        ));
    }
    // both levels active and the target inside level 1's code, outside level 0's: loops that do not nest, which only a
    // restored context or a rewritten RSA/REA makes (a service routine's `MOV dbl(Lmem), RETA` loading CFCT's code 8,
    // then `RETI` restoring it), and no page says which of them the branch leaves \[U\]
    if lv.l1.is_some() && lv.l0.is_some() && inside(1) && !inside(0) {
        return Err(Stop::Invalid(
            "a branch into level 1's loop and out of level 0's: loops that do not nest [U]",
        ));
    }
    if lv.l1.is_some() && !inside(1) {
        lv.l1 = None;
    }
    if lv.l0.is_some() && !inside(0) {
        lv.l0 = None;
        lv.l1 = None;
    }
    set_levels(x, lv)
}

/// After a bundle that did not change the flow: the start of the loop it ended an iteration of, if that loop goes on.
pub(crate) fn loop_back<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>) -> Option<u32> {
    let r = x.r();
    let last = r.loop_back();
    if last == 0 {
        return None;
    }
    // the start as the bundle began: its own write of RSAx comes after the loop decided (Exec::loop_start)
    let rsa = x.loop_start();
    if x.mode(Mode::C54cm) {
        return (last & C54_GOES_ON != 0).then_some(rsa[0]);
    }
    let lv = Levels::of(r.loop_ctx()).ok()?;
    if last & 2 != 0 && lv.l1.is_some() {
        return Some(rsa[1]);
    }
    if last & 1 != 0 && lv.l0.is_some() {
        return Some(rsa[0]);
    }
    None
}

/// The running local loop's start and last bundle (RSA, REA) of the level [`queue`] keeps, for the cost model's memory
/// side (the body enters the queue once); `None` when no local loop runs.
pub(crate) fn local_body(r: Seen<'_>, c54cm: bool) -> Option<(u32, u32)> {
    if r.loop_ctx() & BLOCK == 0 || c54cm {
        return None;
    }
    match Levels::of(r.loop_ctx()).ok()?.local()? {
        0 => Some((r.rsa(0), r.rea(0))),
        _ => Some((r.rsa(1), r.rea(1))),
    }
}

/// The queue a running local loop occupies: the outermost local level's ([`Levels::local`]) 64 bytes from its
/// 4-byte-aligned start.
pub(crate) fn queue<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>) -> [u32; 2] {
    let r = x.r();
    if r.loop_ctx() & BLOCK == 0 || x.mode(Mode::C54cm) {
        return [0; 2];
    }
    let start = match Levels::of(r.loop_ctx()).map(Levels::local) {
        Ok(Some(0)) => r.rsa(0),
        Ok(Some(_)) => r.rsa(1),
        _ => return [0; 2],
    };
    let a = start & !3;
    [a, a + 64]
}

/// After a bundle: a C54x-compatible loop ends when software wrote 0 to BRC0 (SPRU371F §2.10.2.2: BRAF is cleared
/// one cycle later); `wrote` is whether BRC0 changed in the bundle.
pub(crate) fn c54_brc_zero<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, wrote: bool) {
    if wrote && x.r().brc(0) == 0 && x.mode(Mode::C54cm) && x.mode(Mode::Braf) {
        x.set_mode(Mode::Braf, false);
    }
}
