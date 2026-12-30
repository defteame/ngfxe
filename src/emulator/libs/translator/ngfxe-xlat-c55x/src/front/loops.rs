// SPDX-License-Identifier: MPL-2.0

//! **Loops inside the block**: a single repeat over its bundle (unrolled when short), a block repeat over its body, a
//! loop's end, the tripwires' ages.

use super::*;

/// The innermost active block-repeat level of loop context `lc` (the core's [`Levels::innermost`]), if one is; none
/// for a code Table 2-11 reserves.
pub(super) fn innermost(lc: u8) -> Option<usize> {
    Levels::of(lc).ok()?.innermost().map(|(l, _)| l)
}

/// A single repeat's bundle `bd`, run RPTC + 1 times as a loop inside the block (`unit::p::rpt`'s iteration). The
/// fields it writes are forgotten (they change between iterations); each iteration checks the budget, runs the bundle
/// and counts; a side exit leaves between iterations where the interpreter would stand. Under `RPTCC` (the loop
/// context's COND) RPTC's low byte counts and each iteration first tests the condition in RPTC's high byte: where it
/// fails the block makes the failing pass and ends the repeat ([`failing_pass`]), or leaves before the iteration, and
/// the interpreter does both (`rpt::failing_iteration`).
///
/// A plain repeat's bundle may be the innermost block-repeat loop's last: the loop decides only before the repeat's
/// last iteration (`unit::p::gate`), so that iteration is peeled off the others and made as the loop's end
/// ([`loop_end`]), which then also clears the repeat's mark. Such a bundle may reach the I/O space too: each iteration,
/// the last included, starts before the step's edge, and an access that waited ends the block after its iteration, as
/// in any repeat outside the block's loops.
pub(super) fn repeat<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>) -> Translated<()> {
    for op in [Some(&bd.a), bd.b()].into_iter().flatten() {
        if core_x::nonrepeatable(op.row, &op.insn) {
            return Err(no("an instruction that cannot be repeated"));
        }
    }
    let ctx = t.b.known(Field::LOOP_CTX).ok_or(no("the loop context unknown"))?;
    let at_end = loop_last_of(t, bd, ctx as u8)?;
    if at_end.is_some() && ctx & i64::from(COND) != 0 {
        return Err(no("a conditional single repeat at a block-repeat loop's end"));
    }
    // outside the block's loops a repeat's iterations may reach the I/O space, each held to the step's edge
    let io_loop = t.b.loops == 0;
    t.io_loop = io_loop;
    t.single_at_end = at_end.is_some();
    let r = repeat_inner(t, bd, ctx, io_loop, at_end);
    t.single_at_end = false;
    t.io_loop = false;
    r
}

/// The level whose loop's last bundle `bd` is, under loop context `lc`: the innermost active one's, if `bd` covers its
/// REA (and level 0's too, [`loop_end`] decides both); a bundle that covers an outer level's REA alone is left to the
/// interpreter (the levels do not nest, `rpt::loop_end` stops).
fn loop_last_of<B: C55xBus>(t: &Tx, bd: &Bundle<B>, lc: u8) -> Translated<Option<usize>> {
    if lc & BLOCK == 0 {
        return Ok(None);
    }
    let l = innermost(lc).ok_or(no("a block-repeat code Table 2-11 reserves"))?;
    let covers = |l: usize| -> Translated<bool> {
        let rea = t.b.known(Field::REA[l]).ok_or(no("a block repeat's end unknown"))? as u32;
        Ok(bd.a.pc <= rea && rea < bd.next)
    };
    if covers(l)? {
        return Ok(Some(l));
    }
    for o in 0..l {
        if covers(o)? {
            return Err(no("a block-repeat loop's last bundle"));
        }
    }
    Ok(None)
}

/// [`repeat`]'s work: the loop context `ctx`; `io_loop`, a repeat whose iterations may reach the I/O space; `at_end`,
/// the level whose loop's last bundle `bd` is.
fn repeat_inner<B: C55xBus>(
    t: &mut Tx,
    bd: &Bundle<B>,
    ctx: i64,
    io_loop: bool,
    at_end: Option<usize>,
) -> Translated<()> {
    // a dry run: does the repeated bundle reach the I/O space (each iteration's start then held to the step's edge)
    let io = io_loop && {
        let sp = t.save_point();
        let before = t.io_bundles;
        let r = bundle(t, bd, None);
        let io = t.io_bundles != before;
        t.roll(&sp);
        t.io_bundles = before;
        r.is_ok() && io
    };
    if io && at_end.is_some() && !t.io_at_loop_end() {
        return Err(no(
            "a single repeat reaching the I/O space at a block-repeat loop's end",
        ));
    }
    // entered between a single repeat's iterations (the block's start) with the repeated bundle's pointer in the MMRs
    // (a context save or restore): RPTC is taken at its entry value and checked there, so the rest unrolls and each
    // access maps to its MMR (elsewhere the loop form, since a variant per count would use up the pc's variants)
    if t.bundles == 0 && t.b.known(Field::RPTC).is_none() && pointer_in_mmrs(t, bd) {
        let s = i64::from(t.snap.rptc);
        if (0..UNROLL).contains(&s) {
            let _ = t.b.check_at_entry(Field::RPTC, s);
        }
    }
    // a conditional repeat: its condition, RPTC's high byte as `RPTCC` set it (known: a block never starts inside one)
    let cond = if ctx & i64::from(COND) != 0 {
        let rptc =
            t.b.known(Field::RPTC)
                .ok_or(no("a conditional repeat's RPTC unknown"))?;
        let code = (rptc >> 8 & 0x7F) as u32;
        // an overflow test clears the flag it tests (`unit::cond`): each iteration's test a write, the interpreter's
        if matches!(core_x::Cond::decode(code), core_x::Cond::Overflow(..)) {
            return Err(no("a conditional repeat on an overflow flag (its test clears it)"));
        }
        Some(code)
    } else {
        None
    };
    // a short count known at translation: unrolled, each iteration's pointers known (a context save's
    // `RPT #k || PSH dbl(*ARn+)` over the MMRs maps every access at translation)
    if let Some(c) = t.b.known(Field::RPTC)
        && (0..UNROLL).contains(&c)
        && t.b.loops == 0
        && cond.is_none()
    {
        let sp = t.save_point();
        match repeat_unrolled(t, bd, c, ctx, io, at_end) {
            Ok(()) => return Ok(()),
            Err(_) => t.roll(&sp),
        }
    }
    // the dry run: what the bundle writes
    let written = {
        let sp = t.save_point();
        let io_before = t.io_bundles;
        t.b.let_go();
        let r = bundle(t, bd, None);
        let w = t.bundle.last_written.clone();
        t.roll(&sp);
        t.io_bundles = io_before;
        match r? {
            Next::Fall => {}
            Next::Exit | Next::Goto(_) => return Err(no("a flow change repeated")),
        }
        w
    };
    t.b.forget_fields(&written);
    t.b.forget_fields(&[Field::RPTC]);
    let mut writes = written;
    writes.push(Field::RPTC);
    if cond.is_some() {
        writes.push(Field::CSR);
    }
    // a multiply-and-add: its iterations but the last as one sum, ahead of the loop, where nothing stands against it
    if cond.is_none() && !io {
        let sp = t.save_point();
        if sums::ahead(t, bd).is_err() {
            t.roll(&sp);
        }
    }
    // whether the block can make the pass where the condition fails: a dry run of it
    let ends_here = cond.is_some() && !io && t.opts.bus.has(BusRules::FAILING_PASS) && {
        let sp = t.save_point();
        let io_before = t.io_bundles;
        let r = failing_pass(t, bd, ctx, &writes);
        t.roll(&sp);
        t.io_bundles = io_before;
        r.is_ok()
    };
    let steps = ends_here.then(|| writes.clone());
    t.b.loop_begin(writes);
    loop_budget(t, bd.a.pc);
    if let Some(l) = at_end {
        // a loop's last bundle: the iterations but the last in the loop, each where RPTC is not 0 as it begins; the
        // last after it, with the block-repeat loop's decision (no condition here)
        let left = t.b.ld(Field::RPTC);
        let last = t.b.eqz(left);
        t.b.if_(
            last,
            |b| {
                b.emit(ngfxe_xlat::ir::Inst::Break(0));
            },
            |_| {},
        );
        // an iteration that reaches the I/O space starts before the step's edge, or once the step is crossed there
        if io {
            cross_guard(t, bd.a.pc);
        }
        match bundle(t, bd, None)? {
            Next::Fall => {}
            Next::Exit | Next::Goto(_) => return Err(no("a flow change repeated")),
        }
        // an access that waited (an event): the block leaves after the iteration, the next one pending
        let waited = t.bundle.io.wait.take();
        t.b.materialize();
        let cnt = t.b.ld(Field::RPTC);
        let dec = t.b.sub(cnt, Val::C(1));
        t.b.st(Field::RPTC, dec);
        t.bundle.io.wait = waited;
        t.waited_exit(bd.a.pc);
        t.b.loop_end();
        // the only way out but an exit: RPTC at 0
        t.b.assume(Field::RPTC, 0);
        return loop_end(t, l, ctx as u8, bd, true, io);
    }
    if let Some(code) = cond {
        // `rpt::iteration`: the condition before the iteration; where it fails, the block leaves with the iteration
        // not begun
        let c = rows::cond(t, code)?;
        let fails = t.b.eqz(c);
        let pc = i64::from(bd.a.pc);
        t.b.if_(
            fails,
            |b| {
                if ends_here {
                    b.emit(ngfxe_xlat::ir::Inst::Break(0));
                } else {
                    b.exit_with(ExitKind::Side, Val::C(pc), |_| {});
                }
            },
            |_| {},
        );
    }
    if io {
        // an iteration that reaches the I/O space starts before the step's edge, or once the step is crossed there
        cross_guard(t, bd.a.pc);
    }
    match bundle(t, bd, None)? {
        Next::Fall => {}
        Next::Exit | Next::Goto(_) => return Err(no("a flow change repeated")),
    }
    // an access that waited (an event): the block leaves after the iteration
    let waited = t.bundle.io.wait.take();
    t.b.materialize();
    let cnt = t.b.ld(Field::RPTC);
    // `rpt::next_iteration`: the iterations left, RPTC's low byte under `RPTCC`; its last ends with RPTC(7-0) and CSR
    // 0, RPTC(15-8) kept
    let left = if cond.is_some() {
        t.b.and(cnt, Val::C(0xFF))
    } else {
        cnt
    };
    let last = t.b.eqz(left);
    let after = ctx & !i64::from(SINGLE | COND);
    let conditional = cond.is_some();
    t.b.if_(
        last,
        |b| {
            b.st(Field::LOOP_CTX, Val::C(after));
            if conditional {
                b.st(Field::CSR, Val::C(0));
            }
            b.emit(ngfxe_xlat::ir::Inst::Break(0));
        },
        |_| {},
    );
    let dec = t.b.sub(cnt, Val::C(1));
    t.b.st(Field::RPTC, dec);
    t.bundle.io.wait = waited;
    t.waited_exit(bd.a.pc);
    t.b.loop_end();
    if let Some(writes) = steps {
        failing_pass(t, bd, ctx, &writes)?;
    }
    // the only way out but an exit: the repeat ended
    t.b.assume(Field::LOOP_CTX, after);
    t.bundle.io.wait = waited;
    t.waited_exit(bd.next);
    Ok(())
}

/// The pass of a conditional repeat's bundle `bd` whose condition no longer holds (`rpt::iteration`), after the loop of
/// the passes before it (which writes `writes`): the bundle's stores, its address phase once for that pass and once for
/// each of the up to four behind it in the pipeline, then CSR as many as those, RPTC's low byte the passes not made and
/// the loop context `ctx` without the repeat. Nothing where the repeat ended by its count: the loop context says which,
/// so the code is a loop that runs once or not at all.
fn failing_pass<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, ctx: i64, writes: &[Field]) -> Translated<()> {
    let mut writes = writes.to_vec();
    writes.push(Field::LOOP_CTX);
    t.b.forget_fields(&writes);
    t.b.loop_begin(writes);
    let c = t.b.ld(Field::LOOP_CTX);
    let single = t.b.and(c, Val::C(i64::from(SINGLE)));
    let ended = t.b.eqz(single);
    t.b.if_(
        ended,
        |b| {
            b.emit(ngfxe_xlat::ir::Inst::Break(0));
        },
        |_| {},
    );
    t.b.assume(Field::LOOP_CTX, ctx);
    loop_budget(t, bd.a.pc);
    let count = t.b.ld(Field::RPTC);
    let count = t.b.copy(count);
    let left = t.b.and(count, Val::C(0xFF));
    let many = t.b.gts(left, Val::C(4));
    let behind = t.b.select(many, Val::C(4), left);
    let behind = t.b.copy(behind);
    t.failing = Some(t.b.add(behind, Val::C(1)));
    let r = bundle(t, bd, None);
    t.failing = None;
    match r? {
        Next::Fall => {}
        Next::Exit | Next::Goto(_) => return Err(no("a flow change repeated")),
    }
    t.b.materialize();
    let not_made = t.b.add(left, Val::C(1));
    let not_made = t.b.and(not_made, Val::C(0xFF));
    let code = t.b.and(count, Val::C(0xFF00));
    let rptc = t.b.or(code, not_made);
    t.b.st(Field::RPTC, rptc);
    t.b.st(Field::CSR, behind);
    t.b.st(Field::LOOP_CTX, Val::C(ctx & !i64::from(SINGLE | COND)));
    t.b.loop_end();
    Ok(())
}

/// A check before a bundle that reaches the I/O space past the block's first: it starts before the step's edge, or
/// the step is crossed where the run stands ([`ngfxe_xlat::ir::Inst::Cross`]); else a side exit at `pc` with the
/// bundle not begun (the dispatcher crosses the step, or the run ends).
pub(super) fn cross_guard(t: &mut Tx, pc: u32) {
    let (now, cycles) = match t.opts.unit {
        Unit::Bundles => (t.b.steps_now(), false),
        Unit::Cycles => (t.b.cycles_now(), true),
    };
    let ok = t.b.var();
    t.b.emit(ngfxe_xlat::ir::Inst::Cross { dst: ok, now, cycles });
    let _ = t.b.guard(Val::V(ok), i64::from(pc));
}

/// Whether a member of `bd` reaches memory through a pointer whose value at the block's entry lies in the MMRs.
fn pointer_in_mmrs<B: C55xBus>(t: &Tx, bd: &Bundle<B>) -> bool {
    [Some(&bd.a), bd.b()].into_iter().flatten().any(|o| {
        let v = match o.mem_form() {
            Some(MemMode::Ar { n, .. }) => t.snap.ar[usize::from(n & 7)],
            Some(MemMode::Cdp(_)) => t.snap.cdp,
            _ => return false,
        };
        u32::from(v) < MMR_END
    })
}

/// The most iterations of a single repeat unrolled into straight code.
const UNROLL: i64 = 32;

/// A single repeat of `c + 1` iterations unrolled (`rpt::next_iteration`): the bundle, then RPTC counted down, or
/// after the last, the single repeat's bit cleared from the loop context `ctx`; the last at the end of level
/// `at_end`'s loop made as the loop's end ([`loop_end`]).
fn repeat_unrolled<B: C55xBus>(
    t: &mut Tx,
    bd: &Bundle<B>,
    c: i64,
    ctx: i64,
    io: bool,
    at_end: Option<usize>,
) -> Translated<()> {
    for i in 0..=c {
        if i == c
            && let Some(l) = at_end
        {
            return loop_end(t, l, ctx as u8, bd, true, io);
        }
        // an iteration that reaches the I/O space starts before the step's edge
        if io {
            cross_guard(t, bd.a.pc);
        }
        match bundle(t, bd, None)? {
            Next::Fall => {}
            Next::Exit | Next::Goto(_) => return Err(no("a flow change repeated")),
        }
        if i < c {
            t.b.st(Field::RPTC, Val::C(c - 1 - i));
            t.waited_exit(bd.a.pc);
        } else {
            t.b.st(Field::LOOP_CTX, Val::C(ctx & !i64::from(SINGLE | COND)));
            t.waited_exit(bd.next);
        }
    }
    Ok(())
}

/// The block-repeat loop of level `l` (`RPTB`, `RPTBLOCAL`), from its first bundle at `rsa` to its last at `rea`, as a
/// loop inside the block (`unit::p::rpt`'s loop end): the body's bundles, the last one's decision taken before it runs
/// (BRCx decremented if not 0, which the bundle reads, and the loop goes back; at 0 the level ends after it). Returns
/// the pc after the loop and the span's end.
pub(super) fn block_loop<B: C55xBus>(
    t: &mut Tx,
    l: usize,
    rsa: u32,
    rea: u32,
    lc: u8,
    decode: &mut impl FnMut(u32) -> Option<Bundle<B>>,
) -> Translated<(u32, u32)> {
    // the body's bundles, statically: every one falls through, the last covers REA (and no other level's)
    let mut body = Vec::new();
    let mut pc = rsa;
    loop {
        let bd = decode(pc).ok_or(no(LOUD))?;
        let covers = bd.a.pc <= rea && rea < bd.next;
        let rea_other = t.b.known(Field::REA[1 - l]).unwrap_or(-1) as u32;
        if lc & BLOCK >= 7 && bd.a.pc <= rea_other && rea_other < bd.next {
            return Err(no("a loop body that ends another level"));
        }
        pc = bd.next;
        body.push(bd);
        if covers {
            break;
        }
        if body.len() > t.opts.max_bundles as usize || pc > rea {
            return Err(no("a loop body too long or not ending at REA"));
        }
    }
    let span_hi = body.iter().map(|b| b.end).max().unwrap_or(rsa);
    let (after_ctx, q_after) = level_end(t, lc)?;
    // the dry run: what the body writes
    let written = {
        let sp = t.save_point();
        let mut w = Vec::new();
        let mut res = Ok(());
        t.b.let_go();
        for (i, bd) in body.iter().enumerate() {
            let pre = if i + 1 == body.len() { Some(brc_pre(t, l)) } else { None };
            match bundle(t, bd, pre) {
                Ok(Next::Fall) => w.extend(t.bundle.last_written.iter().copied()),
                Ok(Next::Exit | Next::Goto(_)) => res = Err(no("a flow change in a loop body")),
                Err(e) => res = Err(e),
            }
            if res.is_err() {
                break;
            }
        }
        t.roll(&sp);
        res?;
        w
    };
    t.b.forget_fields(&written);
    t.b.forget_fields(&[Field::BRC[l], Field::BRC_SEEN[l]]);
    let mut writes = written;
    writes.extend([Field::BRC[l], Field::BRC_SEEN[l]]);
    // a verdict noted in the body is taken in it: none is left at the loop's end ([`super::bundle`]'s `verdict_after`)
    let verdict = writes.contains(&Field::XCC);
    t.b.loop_begin(writes);
    loop_budget(t, rsa);
    let mut goes_on = Val::C(0);
    for (i, bd) in body.iter().enumerate() {
        let pre = if i + 1 == body.len() {
            let p = brc_pre(t, l);
            goes_on = p.2;
            Some(p)
        } else {
            None
        };
        match bundle(t, bd, pre)? {
            Next::Fall => {}
            Next::Exit | Next::Goto(_) => return Err(no("a flow change in a loop body")),
        }
    }
    t.b.materialize();
    let stop = t.b.eqz(goes_on);
    t.b.if_(
        stop,
        |b| {
            b.st(Field::LOOP_CTX, Val::C(i64::from(after_ctx)));
            b.st(Field::IBQ0, Val::C(i64::from(q_after[0])));
            b.st(Field::IBQ1, Val::C(i64::from(q_after[1])));
            b.emit(ngfxe_xlat::ir::Inst::Break(0));
        },
        |_| {},
    );
    t.b.loop_end();
    if verdict {
        t.b.assume(Field::XCC, 0);
    }
    t.b.assume(Field::LOOP_CTX, i64::from(after_ctx));
    t.b.assume(Field::IBQ0, i64::from(q_after[0]));
    t.b.assume(Field::IBQ1, i64::from(q_after[1]));
    Ok((pc, span_hi))
}

/// `rpt::leave`'s levels: a branch from inside the running block repeats of loop context `lc` to a target inside
/// level l's code where `inside[l]` (`forward`: past the branch's bundle). `None` where the branch leaves every level
/// running, else the levels' code after it; the interpreter's stops (a branch out of a local loop or back within it,
/// into level 1's loop and out of level 0's) as refusals.
///
/// A branch ends levels only where no local loop runs, before or after: the innermost level local refuses it, and
/// Table 2-11 has no external level inside a local one. So the queue (`rpt::queue`, IBQ) is [0, 0] on both sides and
/// the branch leaves it alone (`tests::a_branch_that_ends_levels_leaves_no_queue`).
pub(super) fn leave_levels(lc: u8, inside: [bool; 2], forward: bool) -> Result<Option<u8>, &'static str> {
    let reserved = "a block-repeat code Table 2-11 reserves";
    let before = Levels::of(lc).map_err(|_| reserved)?;
    if let Some((l, Kind::Local)) = before.innermost()
        && !(inside[l] && forward)
    {
        return Err(if inside[l] {
            "a branch back in a local loop"
        } else {
            "a branch out of a local loop (the interpreter stops)"
        });
    }
    if before.l0.is_some() && before.l1.is_some() && inside[1] && !inside[0] {
        return Err("a branch into level 1's loop and out of level 0's (the interpreter stops)");
    }
    let mut after = before;
    if after.l1.is_some() && !inside[1] {
        after.l1 = None;
    }
    if after.l0.is_some() && !inside[0] {
        after.l0 = None;
        after.l1 = None;
    }
    if after == before {
        return Ok(None);
    }
    debug_assert!(
        before.local().is_none() && after.local().is_none(),
        "a branch that ends levels with a local loop running: the queue would change"
    );
    after.code().map(Some).map_err(|_| reserved)
}

/// A branch as a block-repeat loop's last bundle: the loop decided before the bundle (`rpt::loop_end`), then the
/// branch leaves the levels as that decision left them (`rpt::leave`). The loop contexts the taken branch leaves on
/// each of the decision's outcomes, in order: the innermost level going on; at both levels' last bundle (`both`),
/// level 1 ended and level 0 going on; the levels the decision ended. A stop of the interpreter's on any outcome
/// refuses the branch ([`leave_levels`]' refusals).
///
/// A local loop running here refuses it too. Table 2-11 has no external level inside a local one, so that loop is the
/// innermost: a branch out of it or back within it stops the interpreter, and one forward within it lands in the
/// bundle's own words, where the decision's end of the loop would change the queue (IBQ). Where nothing is refused no
/// local loop runs, before the bundle or after it on any outcome, and the queue is [0, 0] throughout
/// (`tests::a_branch_at_a_loop_s_end_leaves_no_queue`).
pub(super) fn ends_at_last(lc: u8, both: bool, inside: [bool; 2], forward: bool) -> Result<Vec<u8>, &'static str> {
    let reserved = "a block-repeat code Table 2-11 reserves";
    let code = |lv: Levels| lv.code().map(|c| (lc & !BLOCK) | c).map_err(|_| reserved);
    let on = Levels::of(lc).map_err(|_| reserved)?;
    let mut ctxs = alloc::vec![lc, code(on.end_innermost())?];
    if both {
        ctxs.push(code(on.end_innermost().end_innermost())?);
    }
    let ends = ctxs
        .into_iter()
        .map(|c| Ok(leave_levels(c, inside, forward)?.map_or(c, |k| (c & !BLOCK) | k)))
        .collect::<Result<Vec<u8>, &'static str>>()?;
    if on.local().is_some() {
        return Err("a branch within a local loop at its last bundle");
    }
    Ok(ends)
}

/// The innermost level's end: the loop context without it ([`Levels::end_innermost`]), and the queue it leaves
/// (`rpt::queue`: its outermost local level's, [`Levels::local`]).
fn level_end(t: &Tx, lc: u8) -> Translated<(u8, [u32; 2])> {
    let reserved = |_| no("a block-repeat code Table 2-11 reserves");
    let after = Levels::of(lc).map_err(reserved)?.end_innermost();
    let q = match after.local() {
        Some(l) => {
            let a = (t.b.known(Field::RSA[l]).ok_or(no("RSA0 unknown"))? as u32) & !3;
            [a, a + 64]
        }
        None => [0, 0],
    };
    Ok(((lc & !BLOCK) | after.code().map_err(reserved)?, q))
}

/// The innermost loop's (level `l`) last bundle `bd` in straight code (the block entered within the loop): the loop's
/// decision, the bundle, then an exit back to RSA while the loop goes on, else the level's end. `single`: the bundle is
/// a single repeat's last iteration, whose mark (`rpt::next_iteration`) the loop context loses after it either way;
/// `io`: that repeat reaches the I/O space, so the iteration starts before the step's edge ([`cross_guard`]). An access
/// of the bundle that waited ends the block on whichever way out the decision takes ([`Tx::waited_exit`]).
pub(super) fn loop_end<B: C55xBus>(
    t: &mut Tx,
    l: usize,
    lc: u8,
    bd: &Bundle<B>,
    single: bool,
    io: bool,
) -> Translated<()> {
    let lc = if single { lc & !(SINGLE | COND) } else { lc };
    if l == 1
        && let Some(rea0) = t.b.known(Field::REA0)
        && bd.a.pc <= rea0 as u32
        && (rea0 as u32) < bd.next
    {
        return loop_end_both(t, lc, bd, single, io);
    }
    let rsa = t.b.known(Field::RSA[l]).ok_or(no("RSA unknown"))?;
    let (after_ctx, q_after) = level_end(t, lc)?;
    if io {
        cross_guard(t, bd.a.pc);
    }
    let ahead = lasts_ahead(t, bd, &[l])?;
    let pre = brc_pre(t, l);
    let on = pre.2;
    t.lasts_ahead = ahead;
    let r = bundle(t, bd, Some(pre));
    t.lasts_ahead = false;
    match r? {
        Next::Fall => {}
        Next::Exit | Next::Goto(_) => return Err(no("a flow change at a loop's end")),
    }
    let waited = t.bundle.io.wait.take();
    if single {
        t.b.st(Field::LOOP_CTX, Val::C(i64::from(lc)));
    }
    waited_way(t, waited, on, rsa as u32);
    t.b.if_(
        on,
        |b| {
            b.exit_with(ExitKind::End, Val::C(rsa), |_| {});
        },
        |_| {},
    );
    t.b.st(Field::LOOP_CTX, Val::C(i64::from(after_ctx)));
    t.b.st(Field::IBQ0, Val::C(i64::from(q_after[0])));
    t.b.st(Field::IBQ1, Val::C(i64::from(q_after[1])));
    t.bundle.io.wait = waited;
    t.waited_exit(bd.next);
    Ok(())
}

/// Under [`Tx::io_at_loop_end`], the BRC tripwire of a loop's last bundle `bd` (levels `lasts`) guarded before it
/// rather than at its commit (where a read of the I/O space would already be made): the same test (`age_now`, an
/// instruction or a pair's two counted) as an exit at the bundle with nothing begun. Whether it was.
fn lasts_ahead<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, lasts: &[usize]) -> Translated<bool> {
    if !t.io_at_loop_end() {
        return Ok(false);
    }
    let n = 1 + i64::from(bd.b().is_some());
    for &l in lasts {
        match age_now(t, l) {
            Val::C(a) if (a + n).min(255) >= 3 => {}
            Val::C(_) => return Err(no("the BRC tripwire at a loop's end")),
            a @ Val::V(_) => {
                let s = t.b.add(a, Val::C(n));
                let ok = t.b.ge_s(s, Val::C(3));
                let _ = t.b.guard(ok, i64::from(bd.a.pc));
            }
        }
    }
    Ok(true)
}

/// A loop's last bundle's way out under `on` (to `pc`): where one of its accesses waited (`waited`) and the way is
/// taken, the block ends there ([`Tx::waited_exit`]).
fn waited_way(t: &mut Tx, waited: Option<Val>, on: Val, pc: u32) {
    if let Some(w) = waited {
        let both = t.b.and(w, on);
        t.bundle.io.wait = Some(t.b.copy(both));
        t.waited_exit(pc);
    }
}

/// Both levels' last bundle (`rpt::loop_end`): level 1 decides (BRC1 decremented if not 0); when it ends, level 0
/// decides too. Then back to RSA1 while level 1 goes on, else to RSA0 while level 0 does (level 1 ended), else on past
/// both. `single` and `io`: as [`loop_end`]'s, `lc` already without the mark; a waited access ends the block on each
/// way out.
fn loop_end_both<B: C55xBus>(t: &mut Tx, lc: u8, bd: &Bundle<B>, single: bool, io: bool) -> Translated<()> {
    let (rsa1, rsa0) = (
        t.b.known(Field::RSA1).ok_or(no("RSA unknown"))?,
        t.b.known(Field::RSA0).ok_or(no("RSA unknown"))?,
    );
    let (ctx1, q1) = level_end(t, lc)?;
    let (ctx0, q0) = level_end(t, ctx1)?;
    if io {
        cross_guard(t, bd.a.pc);
    }
    let ahead = lasts_ahead(t, bd, &[1, 0])?;
    let pre = brc_pre(t, 1);
    let on1 = pre.2;
    let c0 = t.b.ld(Field::BRC0);
    let nz0 = t.b.ne(c0, Val::C(0));
    let off1 = t.b.eqz(on1);
    let on0 = t.b.and(off1, nz0);
    let on0 = t.b.copy(on0);
    let dec0 = t.b.sub(c0, Val::C(1));
    let new0 = t.b.select(on0, dec0, c0);
    t.pre_extra = Some((Field::BRC0, new0, on0));
    t.lasts_ahead = ahead;
    let r = bundle(t, bd, Some(pre));
    t.lasts_ahead = false;
    t.pre_extra = None;
    match r? {
        Next::Fall => {}
        Next::Exit | Next::Goto(_) => return Err(no("a flow change at a loop's end")),
    }
    let waited = t.bundle.io.wait.take();
    if single {
        t.b.st(Field::LOOP_CTX, Val::C(i64::from(lc)));
    }
    waited_way(t, waited, on1, rsa1 as u32);
    t.b.if_(
        on1,
        |b| {
            b.exit_with(ExitKind::End, Val::C(rsa1), |_| {});
        },
        |_| {},
    );
    t.b.st(Field::LOOP_CTX, Val::C(i64::from(ctx1)));
    t.b.st(Field::IBQ0, Val::C(i64::from(q1[0])));
    t.b.st(Field::IBQ1, Val::C(i64::from(q1[1])));
    waited_way(t, waited, on0, rsa0 as u32);
    t.b.if_(
        on0,
        |b| {
            b.exit_with(ExitKind::End, Val::C(rsa0), |_| {});
        },
        |_| {},
    );
    t.b.st(Field::LOOP_CTX, Val::C(i64::from(ctx0)));
    t.b.st(Field::IBQ0, Val::C(i64::from(q0[0])));
    t.b.st(Field::IBQ1, Val::C(i64::from(q0[1])));
    t.bundle.io.wait = waited;
    t.waited_exit(bd.next);
    Ok(())
}

/// A loop iteration's budget check at its head `head` (a side exit there leaves with the iteration not begun): the
/// bundles run so far plus those to the next check within the budget ([`budget_ok`]). Between two checks no static
/// bundle runs twice, so the block never passes its budget.
fn loop_budget(t: &mut Tx, head: u32) {
    let ok = budget_ok(t);
    let _ = t.b.guard(ok, i64::from(head));
}

/// The loop's decision before its last bundle: BRCx decremented if not 0, and whether the loop goes on (0/1).
fn brc_pre(t: &mut Tx, l: usize) -> (Field, Val, Val) {
    let f = Field::BRC[l];
    let c = t.b.ld(f);
    let on = t.b.ne(c, Val::C(0));
    let dec = t.b.sub(c, Val::C(1));
    let new = t.b.select(on, dec, c);
    (f, new, on)
}

/// `unit::p::remember` in the translator's terms: an age is its base in the frame plus the instructions run, capped
/// ([`ngfxe_xlat::frame::Head::ages`]), so a bundle adds nothing to it. BRCx loaded in the bundle restarts its age
/// (age 0 after the bundle), under a condition only where the load happens; no translated row changes MPNMC.
pub(super) fn remember(t: &mut Tx, n: i64) {
    for l in 0..2 {
        if t.bundle.brc_set[l] {
            let i = t.b.instr_now();
            let i = t.b.add(i, Val::C(n));
            let mut base = t.b.sub(Val::C(0), i);
            if let Some(c) = t.bundle.brc_when {
                let old = t.b.ld(Field::AGE_BASE[l]);
                base = t.b.select(c, base, old);
            }
            t.b.st(Field::AGE_BASE[l], base);
            t.bundle.last_written.push(Field::AGE_BASE[l]);
            t.age_reset[l] = true;
        }
    }
}

/// A tripwire's age before the bundle's own instructions (`age` 0 BRC0's, 1 BRC1's, 2 MPNMC's): 255 when the key has
/// it saturated and the block has not restarted it, else as [`remember`] keeps it.
pub(super) fn age_now(t: &mut Tx, age: usize) -> Val {
    let f = [Field::BRC_AGE0, Field::BRC_AGE1, Field::MPNMC_AGE][age];
    let reset = t.age_reset.get(age).copied().unwrap_or(false);
    if !reset && t.b.known(f) == Some(255) {
        return Val::C(255);
    }
    let base = t.b.ld(Field::AGE_BASE[age]);
    let i = t.b.instr_now();
    let a = t.b.add(base, i);
    let big = t.b.gts(a, Val::C(255));
    t.b.select(big, Val::C(255), a)
}

#[cfg(test)]
mod tests {
    use super::{BLOCK, Kind, Levels, ends_at_last, leave_levels};

    /// Over every block-repeat code with a level running, at one level's last bundle and (with two running) at both
    /// levels', and every target: a branch some outcome of the loop's decision does not refuse runs with no local loop,
    /// before the bundle or after it on any outcome (the queue [0, 0] throughout); each outcome's levels are the
    /// decision's (the innermost going on; level 1 ended, level 0 going on; the levels ended) less those the target lies
    /// outside of.
    #[test]
    fn a_branch_at_a_loop_s_end_leaves_no_queue() {
        let mut taken = 0;
        for code in 1..=BLOCK {
            let Ok(on) = Levels::of(code) else {
                assert!(
                    ends_at_last(code, false, [true; 2], true).is_err(),
                    "code {code} refused"
                );
                continue;
            };
            if on.innermost().is_none() {
                continue;
            }
            for both in [false, true] {
                if both && !(on.l0.is_some() && on.l1.is_some()) {
                    continue;
                }
                for bits in 0..8u8 {
                    let inside = [bits & 1 != 0, bits & 2 != 0];
                    let forward = bits & 4 != 0;
                    let Ok(ends) = ends_at_last(code, both, inside, forward) else {
                        continue;
                    };
                    assert_eq!(on.local(), None, "code {code}: a local loop running");
                    let mut decided = alloc::vec![on, on.end_innermost()];
                    if both {
                        decided.push(on.end_innermost().end_innermost());
                    }
                    assert_eq!(ends.len(), decided.len());
                    for (c, d) in ends.iter().zip(decided) {
                        let after = Levels::of(*c & BLOCK).unwrap();
                        let want = Levels {
                            l0: d.l0.filter(|_| inside[0]),
                            l1: d.l1.filter(|_| inside[0] && inside[1]),
                        };
                        assert_eq!(after, want, "code {code}, both {both}, {inside:?}");
                        assert_eq!(after.local(), None, "code {code}: a local loop running after");
                    }
                    taken += 1;
                }
            }
        }
        assert!(taken >= 16, "branches at a loop's end: {taken}");
    }

    /// Over every block-repeat code and every target (inside each level or not, forward or back): where a branch ends
    /// levels, no local loop runs before or after, so the queue is [0, 0] on both sides; and the levels it leaves are
    /// `rpt::leave`'s.
    #[test]
    fn a_branch_that_ends_levels_leaves_no_queue() {
        let mut ended = 0;
        for code in 0..=BLOCK {
            let Ok(before) = Levels::of(code) else {
                assert!(leave_levels(code, [true; 2], true).is_err(), "code {code} refused");
                continue;
            };
            for bits in 0..8u8 {
                let inside = [bits & 1 != 0, bits & 2 != 0];
                let forward = bits & 4 != 0;
                let local_stops = before
                    .innermost()
                    .is_some_and(|(l, k)| k == Kind::Local && !(inside[l] && forward));
                let crossed = before.l0.is_some() && before.l1.is_some() && inside[1] && !inside[0];
                match leave_levels(code, inside, forward) {
                    Err(_) => assert!(local_stops || crossed, "code {code}, {inside:?}, forward {forward}"),
                    Ok(left) => {
                        assert!(!local_stops && !crossed, "code {code}, {inside:?}, forward {forward}");
                        let after = Levels::of(left.unwrap_or(code)).unwrap();
                        let want = Levels {
                            l0: before.l0.filter(|_| inside[0]),
                            l1: before.l1.filter(|_| inside[0] && inside[1]),
                        };
                        assert_eq!(after, want, "code {code}, {inside:?}");
                        if let Some(c) = left {
                            assert_ne!(c, code);
                            assert_eq!(before.local(), None, "code {code}: a local loop running");
                            assert_eq!(after.local(), None, "code {code}: a local loop running after");
                            ended += 1;
                        }
                    }
                }
            }
        }
        assert!(ended >= 6, "branches that end levels: {ended}");
    }
}
