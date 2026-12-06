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
/// and counts; a side exit leaves between iterations where the interpreter would stand.
pub(super) fn repeat<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>) -> Translated<()> {
    for op in [Some(&bd.a), bd.b()].into_iter().flatten() {
        if core_x::nonrepeatable(op.row, &op.insn) {
            return Err(no("an instruction that cannot be repeated"));
        }
    }
    let ctx = t.b.known(Field::LOOP_CTX).ok_or(no("the loop context unknown"))?;
    // outside the block's loops a repeat's iterations may reach the I/O space, each held to the step's edge
    let io_loop = t.b.loops == 0;
    t.io_loop = io_loop;
    let r = repeat_inner(t, bd, ctx, io_loop);
    t.io_loop = false;
    r
}

/// [`repeat`]'s work: the loop context `ctx`; `io_loop`, a repeat whose iterations may reach the I/O space.
fn repeat_inner<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, ctx: i64, io_loop: bool) -> Translated<()> {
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
    // entered between a single repeat's iterations (the block's start) with the repeated bundle's pointer in the MMRs
    // (a context save or restore): RPTC is taken at its entry value and checked there, so the rest unrolls and each
    // access maps to its MMR (elsewhere the loop form, since a variant per count would use up the pc's variants)
    if t.bundles == 0 && t.b.known(Field::RPTC).is_none() && pointer_in_mmrs(t, bd) {
        let s = i64::from(t.snap.rptc);
        if (0..UNROLL).contains(&s) {
            let _ = t.b.check_at_entry(Field::RPTC, s);
        }
    }
    // a short count known at translation: unrolled, each iteration's pointers known (a context save's
    // `RPT #k || PSH dbl(*ARn+)` over the MMRs maps every access at translation)
    if let Some(c) = t.b.known(Field::RPTC)
        && (0..UNROLL).contains(&c)
        && t.b.loops == 0
    {
        let sp = t.save_point();
        match repeat_unrolled(t, bd, c, ctx, io) {
            Ok(()) => return Ok(()),
            Err(_) => t.roll(&sp),
        }
    }
    // the dry run: what the bundle writes
    let written = {
        let sp = t.save_point();
        let io_before = t.io_bundles;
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
    t.b.loop_begin(writes);
    loop_budget(t, bd.a.pc);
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
    let last = t.b.eqz(cnt);
    let after = ctx & !i64::from(SINGLE | COND);
    t.b.if_(
        last,
        |b| {
            b.st(Field::LOOP_CTX, Val::C(after));
            b.emit(ngfxe_xlat::ir::Inst::Break(0));
        },
        |_| {},
    );
    let dec = t.b.sub(cnt, Val::C(1));
    t.b.st(Field::RPTC, dec);
    t.bundle.io.wait = waited;
    t.waited_exit(bd.a.pc);
    t.b.loop_end();
    // the only way out but an exit: the repeat ended
    t.b.assume(Field::LOOP_CTX, after);
    t.bundle.io.wait = waited;
    t.waited_exit(bd.next);
    Ok(())
}

/// A check before a bundle that reaches the I/O space past the block's first: it starts before the step's edge, or
/// the step is crossed where the run stands ([`ngfxe_xlat::ir::Inst::Cross`]); else a side exit at `pc` with the
/// bundle not begun (the dispatcher crosses the step, or the run ends).
fn cross_guard(t: &mut Tx, pc: u32) {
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
/// after the last, the single repeat's bit cleared from the loop context `ctx`.
fn repeat_unrolled<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, c: i64, ctx: i64, io: bool) -> Translated<()> {
    for i in 0..=c {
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
    t.b.assume(Field::LOOP_CTX, i64::from(after_ctx));
    t.b.assume(Field::IBQ0, i64::from(q_after[0]));
    t.b.assume(Field::IBQ1, i64::from(q_after[1]));
    Ok((pc, span_hi))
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
/// decision, the bundle, then an exit back to RSA while the loop goes on, else the level's end.
pub(super) fn loop_end<B: C55xBus>(t: &mut Tx, l: usize, lc: u8, bd: &Bundle<B>) -> Translated<()> {
    if l == 1
        && let Some(rea0) = t.b.known(Field::REA0)
        && bd.a.pc <= rea0 as u32
        && (rea0 as u32) < bd.next
    {
        return loop_end_both(t, lc, bd);
    }
    let rsa = t.b.known(Field::RSA[l]).ok_or(no("RSA unknown"))?;
    let (after_ctx, q_after) = level_end(t, lc)?;
    let pre = brc_pre(t, l);
    let on = pre.2;
    match bundle(t, bd, Some(pre))? {
        Next::Fall => {}
        Next::Exit | Next::Goto(_) => return Err(no("a flow change at a loop's end")),
    }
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
    Ok(())
}

/// Both levels' last bundle (`rpt::loop_end`): level 1 decides (BRC1 decremented if not 0); when it ends, level 0
/// decides too. Then back to RSA1 while level 1 goes on, else to RSA0 while level 0 does (level 1 ended), else on past
/// both.
fn loop_end_both<B: C55xBus>(t: &mut Tx, lc: u8, bd: &Bundle<B>) -> Translated<()> {
    let (rsa1, rsa0) = (
        t.b.known(Field::RSA1).ok_or(no("RSA unknown"))?,
        t.b.known(Field::RSA0).ok_or(no("RSA unknown"))?,
    );
    let (ctx1, q1) = level_end(t, lc)?;
    let (ctx0, q0) = level_end(t, ctx1)?;
    let pre = brc_pre(t, 1);
    let on1 = pre.2;
    let c0 = t.b.ld(Field::BRC0);
    let nz0 = t.b.ne(c0, Val::C(0));
    let off1 = t.b.eqz(on1);
    let on0 = t.b.and(off1, nz0);
    let on0 = t.b.copy(on0);
    let dec0 = t.b.sub(c0, Val::C(1));
    let new0 = t.b.select(on0, dec0, c0);
    t.pre_extra = Some((Field::BRC0, new0));
    let r = bundle(t, bd, Some(pre));
    t.pre_extra = None;
    match r? {
        Next::Fall => {}
        Next::Exit | Next::Goto(_) => return Err(no("a flow change at a loop's end")),
    }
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
/// (age 0 after the bundle); no translated row changes MPNMC.
pub(super) fn remember(t: &mut Tx, n: i64) {
    for l in 0..2 {
        if t.bundle.brc_set[l] {
            let i = t.b.instr_now();
            let i = t.b.add(i, Val::C(n));
            let base = t.b.sub(Val::C(0), i);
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
