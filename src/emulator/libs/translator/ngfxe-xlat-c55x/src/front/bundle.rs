// SPDX-License-Identifier: MPL-2.0

//! **A bundle**: its fetch, its members in order or as a pair decided at translation (a conditional member's
//! writes, a standalone `XCC`, the soft-dual packets, a pair whose second member goes first).

use super::*;

/// The register fields among `writes`, in order.
fn reg_fields(writes: &[Wr]) -> Vec<Field> {
    writes
        .iter()
        .filter_map(|w| if let Wr::Reg(f, _) = w { Some(*f) } else { None })
        .collect()
}

/// The register writes among `writes`, in order.
fn reg_writes(writes: &[Wr]) -> Vec<(Field, Val)> {
    writes
        .iter()
        .filter_map(|w| if let Wr::Reg(f, v) = w { Some((*f, *v)) } else { None })
        .collect()
}

/// A member's register writes of the fields its address phase wrote, in order.
fn ad_writes(m: &Member) -> Vec<(Field, Val)> {
    m.writes
        .iter()
        .filter_map(|w| match w {
            Wr::Reg(f, v) if m.ad.contains(f) => Some((*f, *v)),
            _ => None,
        })
        .collect()
}

/// The one-write rule on `ST0_55`: no status bit written by both members.
fn st0_clash(a: &Member, b: &Member) -> Translated<()> {
    if a.st0_mask & b.st0_mask != 0 {
        return Err(no("one status bit written by both members"));
    }
    Ok(())
}

/// One bundle: the budget's check, its members' semantics (`pre`: a loop's decision before it), the commit.
pub(super) fn bundle<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, pre: Option<(Field, Val, Val)>) -> Translated<Next> {
    if bd.stop().is_some() || bd.rule != 0 || bd.second_alone {
        return Err(no("a bundle the gate decides"));
    }
    // TI's hardware extensions: the coprocessor is the bus's, reached by the interpreter ([`COPR`])
    #[cfg(not(feature = "copr"))]
    if bd.holds_copr() {
        return Err(no(COPR));
    }
    // ... or by the block, where the options say the bus carries one ([`FrontOptions::copr`])
    #[cfg(feature = "copr")]
    let copr = if bd.holds_copr() { Some(copr_of(t, bd)?) } else { None };
    if t.failing.is_some() {
        only_stores_and_steps(t, bd)?;
    }
    // program addresses 000000h-0000BFh are the MMR block's: a fetch there stops (`Lead3::bundle`)
    if bd.a.pc < 0xC0 {
        return Err(no(
            "a fetch from the MMR block's program addresses (the interpreter stops)",
        ));
    }
    // a local loop running allows no call, return, indirect branch or software interrupt, wherever the loop lies (an
    // interrupt's entry in a vector's slot may leave one running, `unit::p::rpt`'s `local_rules`)
    if core_x::stops_in_local(bd) {
        let lc = t.b.known(Field::LOOP_CTX).ok_or(no("the loop context unknown"))?;
        if Levels::of(lc as u8)
            .ok()
            .and_then(|l| l.innermost())
            .is_some_and(|(_, k)| k == Kind::Local)
            && !t.mode(Mode::C54cm)?
        {
            return Err(no("a call or a return in a local loop (the interpreter stops)"));
        }
    }
    // memory that waits is fetched through the instruction cache (`Lead3::bundle`) unless a single repeat iterates the
    // bundle or a local loop's queue holds it; a repeat's set-up fetches are charged after the bundle
    // ([`Tx::setup_due`])
    let mut fetch = FetchState {
        costs: bd.fetch_wait != 0 || bd.cacheable,
        waits: bd.fetch_wait != 0,
        ..FetchState::default()
    };
    let mut own_fetch = false;
    if fetch.costs {
        let lc = t.b.known(Field::LOOP_CTX).ok_or(no("the loop context unknown"))?;
        let q = [
            t.b.known(Field::IBQ0).ok_or(no("the queue unknown"))? as u32,
            t.b.known(Field::IBQ1).ok_or(no("the queue unknown"))? as u32,
        ];
        fetch.single_before = lc & i64::from(SINGLE) != 0;
        fetch.ibq_before = q;
        let queued = q[0] <= bd.a.pc && bd.a.pc < q[1];
        own_fetch = !fetch.single_before && !queued;
    }
    // a standalone XCC's verdict pending for this bundle (`xcc::gate`), taken as it starts
    let pending = t.xcc_next.take();
    #[cfg(feature = "copr")]
    if copr.is_some() && pending.is_some() {
        return Err(no(COPR_XCC));
    }
    // a conditional execution in the bundle: a lone XCC/XCCPART, or a 0x9E one as the pair's second (the gate's
    // verdict on the first); a 0x9F one as the pair's second decides for the bundle after the pair
    // ([`verdict_after`]), on the Lead3 the interpreter's (its verdict then enters the next block as a standalone XCC's
    // does)
    let lone_xcc = bd.b().is_none() && core_x::is_xcc(&bd.a);
    let xcc = match bd.b() {
        Some(b) if bd.xcc && core_x::is_xcc(b) && b.insn.head() == 0x9E && !core_x::is_xcc(&bd.a) => Some(b),
        Some(b) if bd.xcc && core_x::is_xcc(b) && b.insn.head() == 0x9F => {
            if !t.rev2() {
                return Err(no(XCC_9F));
            }
            None
        }
        _ if bd.xcc && !lone_xcc => return Err(no("a conditional execution the translator does not take")),
        _ => None,
    };
    // a loop's last bundle under a standalone XCC's verdict: the gate's writes (the loop's decision) made whatever the
    // verdict, the members' under it
    let loop_xcc = pre.is_some();
    if pending.is_some() && (bd.xcc || bd.soft_dual().is_some() || (pre.is_some() && !loop_xcc)) {
        return Err(no(
            "a standalone XCC's verdict on a conditional, soft-dual or loop-ending bundle",
        ));
    }
    let lc = t.b.known(Field::LOOP_CTX).ok_or(no("the loop context unknown"))?;
    if lc as u8 & BLOCK != 0 && pre.is_none() && !t.single_at_end {
        // a bundle that ends a block-repeat iteration only in `block_loop`, at a loop's end (`loop_end`), or as a single
        // repeat's iteration before its last
        let (lo, hi) = (bd.a.pc, bd.next);
        let active = innermost(lc as u8).map_or(0, |i| i + 1);
        for l in 0..active {
            let Some(rea) = t.b.known(Field::REA[l]) else {
                return Err(no("a block repeat's end unknown"));
            };
            let rea = rea as u32;
            if lo <= rea && rea < hi {
                return Err(no("a block-repeat loop's last bundle"));
            }
        }
    }
    t.bundle = BundleState::start(bd, pre, pending, fetch);
    #[cfg(feature = "copr")]
    {
        t.bundle.copr = copr.map(|c| (c, rows::copr_place(&bd.a)));
    }
    // a segment's mark (outside loops; a loop's head checks its own): the budget checked for the bundles to the next
    // mark. Marks fall at bundles 1, 2, 4, 8, ... up to a segment apart, so a block asks one bundle at its entry and a
    // short budget runs at least half of what it allows
    let seg = t.opts.segment;
    let due = match t.marks.last().copied() {
        None => 1,
        Some(m) if m < seg => (m * 2).min(seg),
        Some(m) => m + seg,
    };
    if seg > 0 && t.b.loops == 0 && t.bundles > 0 && t.bundles >= due {
        t.marks.push(t.bundles);
        let ok = budget_ok(t);
        t.guard(ok)?;
    }
    // its fetch through the cache (its own, and when made again the set-up fetches of a repeat it sets up): each block
    // of lines checked with the bundle's guards, its own filled at its commit where they miss (`fill_here`)
    let mut blocks = core::mem::take(&mut t.setup_guards);
    let mut own = Vec::new();
    if own_fetch {
        if bd.cacheable && !t.cache_on && bd.fetch_wait != 0 {
            t.plain_fetch(bd, pre.is_none())?;
        } else {
            t.bundle.fetch.lines = t.fetch_of(bd, bd.a.pc, &mut own)?;
        }
    }
    let mut guarded = t.fetch_guards(&blocks);
    if guarded.is_ok() && !own.is_empty() {
        let lo = bd.a.pc;
        let hi = lo.wrapping_add(bd.next.wrapping_sub(lo) & 0xFF_FFFF);
        match fill_here(t, pre.is_none(), (lo, hi)) {
            Some(frozen) => t.fetch_fill(&own, (lo, hi), frozen),
            None => guarded = t.fetch_guards(&own),
        }
    }
    blocks.clear();
    t.setup_guards = blocks;
    guarded?;
    let pair = bd.b();
    // the members start: past the fetch, which reads a mode as the views stand
    t.m = alloc::vec![Member::default()];
    t.cur = 0;
    t.pre_view.clear();
    if let Some((f, v, _)) = pre {
        // the loop's decision, the gate's before either member runs: BRCx as every member reads it, and the tripwires'
        // memory following it
        let seen = if f == Field::BRC0 {
            Field::BRC_SEEN0
        } else {
            Field::BRC_SEEN1
        };
        t.wr(f, v);
        t.wr(seen, v);
        if let Some((f0, v0, on0)) = t.pre_extra.take() {
            t.wr(f0, v0);
            t.wr(Field::BRC_SEEN0, v0);
            t.bundle.loop_last0 = true;
            t.bundle.loop_on0 = Some(on0);
        }
        t.pre_view = reg_writes(&t.m[0].writes);
    }
    if bd.soft_dual().is_some() {
        return soft(t, bd, lc);
    }
    if lone_xcc {
        return xcc_alone(t, bd, lc);
    }
    if let Some(xb) = xcc {
        // `xcc::gate`: the verdict before the first runs (an overflow test's clear of ACOVx is refused: its pair rule);
        // the first then runs, or nothing of it (`XCC`), or its address phase alone (`XCCPART`)
        if core_x::row_flags(bd.a.row) & core_x::CONTROL != 0 {
            return Err(no("XCC controlling a program-control instruction"));
        }
        let code = xb.f(b'C') & 0x7F;
        if matches!(core_x::Cond::decode(code), core_x::Cond::Overflow(..)) {
            return Err(no("XCC on an overflow flag"));
        }
        let part = core_x::is_xcc_part(xb);
        let c = rows::cond(t, code)?;
        // the gate's writes (a loop's decision) are not the controlled instruction's: never conditional
        let before = t.m.first().map_or(0, |m| m.writes.len());
        row_checked(t, &bd.a)?;
        brc_load_under(t, c, part)?;
        let ad_only = core_x::address_phase_only(&bd.a);
        conditional(t, 0, c, part, ad_only, before);
        if t.m[0].jump.is_some() {
            return Err(no("XCC on a flow change"));
        }
        // the flush is charged where the row runs: under a verdict not known true, the interpreter's
        if t.bundle.flush && c != Val::C(1) {
            return Err(no("XCC on a pipeline flush"));
        }
        // the XCC row itself: nothing (`xcc::row` in a pair)
        return commit(t, bd, true, lc);
    }
    if let Some(b) = pair.filter(|_| bd.xcc) {
        return verdict_after(t, bd, b, lc);
    }
    if let Some(b) = pair {
        if core_x::address_phase_only(b) {
            // `run_pair`'s b_first: the second runs first
            if pending.is_some() {
                return Err(no("a standalone XCC's verdict on a pair whose second runs first"));
            }
            let pre: Vec<Wr> = t.m.first().map(|m| m.writes.clone()).unwrap_or_default();
            return second_first(t, bd, lc, pre, false);
        }
        if !core_x::address_phase_only(&bd.a)
            && let Some((d, both)) = core_x::stack_step(b.row)
        {
            // a push's or a pop's second moves SP in the address phase: the first's execute phase reads the moved SP,
            // its addresses the SP before the pair
            if (both && !t.rev2()) || t.key.stack == StackMode::Single32 {
                return Err(no("a second that moves both stacks"));
            }
            if both {
                let ssp = t.rd(Field::SSP);
                let n = t.b.add(ssp, Val::C(i64::from(d)));
                let n = t.b.zext(n, 16);
                let n = t.b.copy(n);
                t.m[0].view.push((Field::SSP, n));
            }
            let sp = t.rd(Field::SP);
            let n = t.b.add(sp, Val::C(i64::from(d)));
            let n = t.b.zext(n, 16);
            let n = t.b.copy(n);
            t.m[0].view.push((Field::SP, n));
            t.m[0].ad_pre = true;
        }
    }
    row_checked(t, &bd.a)?;
    if pair.is_some() && core_x::address_phase_only(&bd.a) {
        // an address-phase first: all its writes are the address phase's, which the second reads
        t.m[0].ad = reg_fields(&t.m[0].writes);
    }
    if let Some(b) = pair {
        // the second reads the registers before the pair with the first's address-phase writes
        t.m.push(Member {
            view: ad_writes(&t.m[0]),
            ..Member::default()
        });
        t.cur = 1;
        row_checked(t, b)?;
        // the one-write rule decided statically: no field (or ST0 bit) written by both members
        let (fa, fb) = (reg_fields(&t.m[0].writes), reg_fields(&t.m[1].writes));
        for f in &fb {
            if *f == Field::ST0 {
                st0_clash(&t.m[0], &t.m[1])?;
                continue;
            }
            if fa.contains(f) {
                return Err(no("one register written by both members"));
            }
        }
        if t.m[0].jump.is_some() && t.m[1].jump.is_some() {
            return Err(no("two flow changes in a pair"));
        }
    }
    if let Some((c, part)) = pending {
        // `xcc::gate`'s standalone verdict, consumed here: each member runs, or nothing of it (XCC), or its address
        // phase alone (XCCPART); the gate's own writes (a loop's decision at its last bundle, `pre_view`) are made
        // whatever the verdict
        let gate = t.pre_view.len();
        for (k, op) in [Some(&bd.a), pair].into_iter().flatten().enumerate() {
            if core_x::row_flags(op.row) & core_x::CONTROL != 0 {
                return Err(no("XCC controlling a program-control instruction"));
            }
            if t.m.get(k).is_some_and(|m| m.jump.is_some()) {
                return Err(no("XCC on a flow change"));
            }
            let ad_only = core_x::address_phase_only(op);
            conditional(t, k, c, part, ad_only, if k == 0 { gate } else { 0 });
        }
        // the flush is charged where the row runs: under a verdict not known true, the interpreter's
        if t.bundle.flush && c != Val::C(1) {
            return Err(no("XCC on a pipeline flush"));
        }
        brc_load_under(t, c, part)?;
        t.cur = 0;
        t.wr(Field::XCC, Val::C(0));
    }
    failing_writes(t)?;
    commit(t, bd, pair.is_some(), lc)
}

/// A bundle whose pass under a failed `RPTCC` condition the block may make ([`Tx::failing`]): members that access memory
/// or compute, no conditional execution, no program control, no stack, no address-phase row, no coprocessor.
fn only_stores_and_steps<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>) -> Translated<()> {
    let plain = |o: &Op<B>| {
        core_x::row_flags(o.row) & (core_x::CONTROL | core_x::STACK) == 0
            && !core_x::address_phase_only(o)
            && !core_x::is_xcc(o)
    };
    if bd.xcc
        || bd.holds_copr()
        || t.xcc_next.is_some()
        || !plain(&bd.a)
        || !bd.b().is_none_or(plain)
        || t.mode(Mode::C54cm)?
    {
        return Err(no(FAILING));
    }
    Ok(())
}

/// The held writes of a conditional repeat's failing pass ([`Tx::failing`], `rpt::failing_iteration`): the stores to
/// memory stay, each pointer moves as often as the address phase runs, and nothing the execute phase leaves in a
/// register stays. A step is an addition here, so so many of them are one.
fn failing_writes(t: &mut Tx) -> Translated<()> {
    let Some(times) = t.failing else { return Ok(()) };
    let s = &t.bundle;
    if s.bent || s.flush || s.repeat_set || s.end_after || s.brc_set != [false; 2] || s.xmem_mmr {
        return Err(no(FAILING));
    }
    for k in 0..t.m.len() {
        let m = core::mem::take(&mut t.m[k]);
        if m.jump.is_some() {
            return Err(no(FAILING));
        }
        let mut writes = Vec::new();
        for (i, w) in m.writes.iter().enumerate() {
            match *w {
                Wr::Mem(..) => writes.push(*w),
                Wr::Reg(f, v) if m.ad_idx.contains(&i) => {
                    if !(Field::AR.contains(&f) || f == Field::CDP) {
                        return Err(no(FAILING));
                    }
                    let was = t.b.ld(f);
                    let step = t.b.sub(v, was);
                    let all = t.b.mul(step, times);
                    let to = t.b.add(was, all);
                    let to = t.b.zext(to, 16);
                    writes.push(Wr::Reg(f, to));
                }
                Wr::Reg(..) => {}
                Wr::Port(..) | Wr::Far(..) | Wr::FarLong(..) => return Err(no(FAILING)),
            }
        }
        t.m[k] = Member {
            writes,
            reads: m.reads,
            ad: m.ad,
            ..Member::default()
        };
    }
    Ok(())
}

/// Why a conditional repeat's failing pass is left to the interpreter.
const FAILING: &str = "a conditional repeat's failing pass that does more than store and step pointers";

/// The `copr()` operation of a bundle that holds one of TI's hardware extensions' encodings, where the block may make
/// it: the bus carries the coprocessor ([`FrontOptions::copr`]), and no conditional execution decides the bundle (a
/// paired `XCC`; a standalone one's verdict is refused where it is taken).
#[cfg(feature = "copr")]
fn copr_of<B: C55xBus>(t: &Tx, bd: &Bundle<B>) -> Translated<ngfxe_isa_c55x::copr::Copr> {
    if !t.opts.copr {
        return Err(no(COPR));
    }
    if bd.xcc {
        return Err(no(COPR_XCC));
    }
    let c = match bd.b() {
        Some(_) => bd.copr().copied(),
        None => ngfxe_isa_c55x::copr::of(&bd.a.insn, None, false),
    };
    c.ok_or(no(COPR))
}

/// Member `k`'s writes from its `from`-th made conditional on `c` (0/1): a register write becomes a select of the new
/// value and the one before, a memory write gets the condition. Under `XCCPART` (`part`) the address-phase writes stay
/// unconditional (a row wholly in the address phase, `ad_only`, keeps them all).
fn conditional(t: &mut Tx, k: usize, c: Val, part: bool, ad_only: bool, from: usize) {
    if c == Val::C(1) {
        // known to run: as if unconditional
        return;
    }
    if (!t.bundle.io.addrs.is_empty() || !t.bundle.io.far_addrs.is_empty()) && !t.bundle.io.inert {
        t.bundle.io.fail = Some("a port access under a conditional execution");
        return;
    }
    if part && ad_only {
        return;
    }
    // its reads are its read phase's: not made when the verdict is false (`XCC`: nothing of it; `XCCPART`: its
    // address phase alone)
    t.reads_under(k, from, c);
    let Some(m) = t.m.get_mut(k) else { return };
    let ad = m.ad_idx.clone();
    let mut writes = core::mem::take(&mut m.writes);
    let from = from.min(writes.len());
    let mut out: Vec<Wr> = writes.drain(..from).collect();
    // each field's value so far: what a write not made leaves (the writes before the controlled instruction's, the
    // address phase's kept)
    let mut last = reg_writes(&out);
    for (i, w) in writes.into_iter().enumerate() {
        out.push(match w {
            Wr::Reg(f, v) if part && ad.contains(&(from + i)) => {
                last.push((f, v));
                Wr::Reg(f, v)
            }
            Wr::Reg(f, v) => {
                let old = match last.iter().rev().find(|(g, _)| *g == f) {
                    Some(&(_, x)) => x,
                    None => t.b.ld(f),
                };
                let n = t.b.select(c, v, old);
                let n = t.b.copy(n);
                last.push((f, n));
                Wr::Reg(f, n)
            }
            Wr::Mem(a, v, None) => Wr::Mem(a, v, Some(c)),
            Wr::Mem(a, v, Some(d)) => Wr::Mem(a, v, Some(t.b.and(c, d))),
            w @ Wr::Port(..) => w,
            w @ (Wr::Far(..) | Wr::FarLong(..)) => {
                t.bundle.io.fail = Some("another page's word written under a condition");
                w
            }
        });
    }
    if let Some(m) = t.m.get_mut(k) {
        m.writes = out;
    }
}

/// A BRC load in a bundle under the condition `c` (0/1) of an `XCC`: the tripwires' memory sees it only where it
/// happens, so its age restarts there alone ([`loops::remember`]). Revision 2's; under `XCCPART` (`part`) and on the
/// Lead3 such a bundle is the interpreter's.
fn brc_load_under(t: &mut Tx, c: Val, part: bool) -> Translated<()> {
    if t.bundle.brc_set == [false; 2] {
        return Ok(());
    }
    if part || !t.rev2() {
        return Err(no("XCC on a BRC load"));
    }
    if c != Val::C(1) {
        t.bundle.brc_when = Some(t.b.copy(c));
    }
    Ok(())
}

/// A pair whose second is an `XCC`/`XCCPART` with head `0x9F` (`xcc::gate`, the delta register's `L3-XCC-9F`): its
/// condition on the registers the pair starts from, its verdict for the bundle after the pair, as a standalone
/// `0x96`'s ([`xcc_alone`]); the first runs whatever the condition. Revision 2's. As a loop's last bundle the
/// interpreter stops.
fn verdict_after<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, xb: &Op<B>, lc: i64) -> Translated<Next> {
    if t.bundle.loop_last.is_some() || !t.pre_view.is_empty() {
        return Err(no(XCC_9F));
    }
    if core_x::is_xcc(&bd.a) || core_x::row_flags(bd.a.row) & core_x::CONTROL != 0 {
        return Err(no(
            "an XCC beside a program-control instruction (the interpreter stops)",
        ));
    }
    let code = xb.f(b'C') & 0x7F;
    if matches!(core_x::Cond::decode(code), core_x::Cond::Overflow(..)) {
        return Err(no("XCC on an overflow flag"));
    }
    let part = core_x::is_xcc_part(xb);
    let c = rows::cond(t, code)?;
    let c = t.b.copy(c);
    row_checked(t, &bd.a)?;
    if t.bundle.end_after {
        return Err(no("an XCC beside an instruction that ends its block"));
    }
    let v = t.b.select(c, Val::C(1), Val::C(if part { 3 } else { 2 }));
    t.wr(Field::XCC, v);
    let next = commit(t, bd, true, lc)?;
    t.xcc_next = Some((c, part));
    Ok(next)
}

/// A lone `XCC`/`XCCPART` (`xcc::row`): a standalone `0x96` notes its verdict for the next bundle (`FlowState::xcc`:
/// 1 runs, 2 skipped, 3 its address phase only), which is translated under it; a lone `0x9E` evaluates its condition
/// for its side effect (an overflow test clears ACOVx). A `0x9E` or `0x9F` alone is a branch into its pair, a bundle
/// the gate decides, refused before this; a `0x9F` that comes here all the same is the interpreter's ([`XCC_9F`]). Not
/// inside a loop (the verdict would cross an iteration).
fn xcc_alone<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, lc: i64) -> Translated<Next> {
    let o = &bd.a;
    if t.b.loops > 0 || t.bundle.loop_last.is_some() || t.pre_view.iter().any(|_| true) {
        return Err(no("a standalone XCC in a loop"));
    }
    let code = o.f(b'C') & 0x7F;
    match o.insn.head() {
        0x96 => {
            let part = core_x::is_xcc_part(o);
            let c = rows::cond(t, code)?;
            let c = t.b.copy(c);
            let v = t.b.select(c, Val::C(1), Val::C(if part { 3 } else { 2 }));
            t.wr(Field::XCC, v);
            let next = commit(t, bd, false, lc)?;
            t.xcc_next = Some((c, part));
            Ok(next)
        }
        0x9E => {
            let _ = rows::cond(t, code)?;
            commit(t, bd, false, lc)
        }
        _ => Err(no(XCC_9F)),
    }
}

/// A soft-dual packet (`cpu::run_pair`'s soft path, the delta register's `L3-SD-FAMILY`): both members are memory
/// operations whose addresses are formed from the registers before the packet; the first's execute phase reads the
/// second's address-phase pointer updates, and the second's reads the first's. One dual operand's AR updated by both
/// to one value is one write (`L3-DUAL-ONE-MOD`, `R2-DUAL-ONE-MOD`, guarded); any other register both write, in one
/// phase or across the two, is the interpreter's (a stop or a tripwire there).
///
/// An address-phase first (`AMAR`) forms its update from the registers before the packet, as its address (`run_pair`'s
/// address-phase first), and the second's execute phase reads what it left. Its reads are all the address phase's
/// (`Tx::rd_ad` under `ad_pre`), which no member's view reaches: not the second's updates computed ahead, nor the
/// writes of an address-phase second, which runs first ([`second_first`]).
fn soft<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, lc: i64) -> Translated<Next> {
    let (a, b) = (&bd.a, bd.b().ok_or(no("a soft-dual packet without its second"))?);
    use core_x::{address_phase_only as adp, row_flags as flags};
    if flags(a.row) & core_x::STACK != 0 || flags(b.row) & core_x::STACK != 0 {
        return Err(no("a stack member of a soft-dual packet"));
    }
    // the gate's writes (a loop's decision), the first member's first
    let pre: Vec<Wr> = t.m.first().map(|m| m.writes.clone()).unwrap_or_default();
    if adp(b) {
        return soft_mar(t, bd, lc, pre);
    }
    if adp(a) && a.has(b'Y') {
        return Err(no("an address taken into an extended register beside a memory operand"));
    }
    // the second's address-phase updates, from the registers before the packet
    t.m = alloc::vec![Member {
        ad_pre: true,
        ..Member::default()
    }];
    t.cur = 0;
    if ea::packet_far(t, a)? {
        // a word outside the internal RAM is read past every guard of the bundle, so the second is made first: each
        // reads what the other's address phase left and none of its results, and no write is made before the commit
        let ahead = ea::dual_updates(t, a, flags(a.row) & core_x::LONG != 0)?;
        t.m = alloc::vec![Member {
            view: ahead,
            ad_pre: true,
            ..Member::default()
        }];
        row_checked(t, b)?;
        let second = core::mem::take(&mut t.m[0]);
        t.m = alloc::vec![Member {
            view: ad_writes(&second),
            ad_pre: true,
            writes: pre,
            ..Member::default()
        }];
        row_checked(t, a)?;
        t.m.push(second);
        t.cur = 1;
    } else {
        let ahead = ea::dual_updates(t, b, flags(b.row) & core_x::LONG != 0)?;
        // the first: it reads them; its addresses from the registers before
        t.m = alloc::vec![Member {
            view: ahead,
            ad_pre: true,
            writes: pre,
            ..Member::default()
        }];
        row_checked(t, a)?;
        t.m.push(Member {
            view: ad_writes(&t.m[0]),
            ad_pre: true,
            ..Member::default()
        });
        t.cur = 1;
        row_checked(t, b)?;
    }
    // the one-write rule: the two members' writes by phase
    let split = |m: &Member| -> (Vec<Field>, Vec<Field>) {
        let mut ad = Vec::new();
        let mut ex = Vec::new();
        for w in &m.writes {
            if let Wr::Reg(f, _) = w {
                if m.ad.contains(f) {
                    ad.push(*f);
                } else {
                    ex.push(*f);
                }
            }
        }
        (ad, ex)
    };
    let ((aad, aex), (bad, bex)) = (split(&t.m[0]), split(&t.m[1]));
    for f in &bex {
        if *f == Field::ST0 {
            st0_clash(&t.m[0], &t.m[1])?;
            continue;
        }
        if aex.contains(f) || aad.contains(f) {
            return Err(no("one register written by both members"));
        }
    }
    let mut drop_b = Vec::new();
    for f in &bad {
        if aex.contains(f) {
            return Err(no("a register written in both phases"));
        }
        if aad.contains(f) {
            // `one_mod_across`: an AR both dual operands leave at one value is one write
            if !Field::AR.contains(f) || a.dual_code().is_none() || b.dual_code().is_none() {
                return Err(no("a register both members' address phases write"));
            }
            let last = |m: &Member| {
                m.writes.iter().rev().find_map(|w| match w {
                    Wr::Reg(g, v) if g == f => Some(*v),
                    _ => None,
                })
            };
            let (va, vb) = (last(&t.m[0]), last(&t.m[1]));
            if let (Some(va), Some(vb)) = (va, vb) {
                let same = t.b.eq(va, vb);
                t.guard(same)?;
            }
            drop_b.push(*f);
        }
    }
    t.m[1]
        .writes
        .retain(|w| !matches!(w, Wr::Reg(f, _) if drop_b.contains(f)));
    if t.m[0].jump.is_some() || t.m[1].jump.is_some() {
        return Err(no("a flow change in a soft-dual packet"));
    }
    failing_writes(t)?;
    commit(t, bd, true, lc)
}

/// A soft-dual packet whose second is an address-phase row (`L3-SD-MAR`: a memory first and a modify-address-register
/// second), made by [`second_first`].
fn soft_mar<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, lc: i64, pre: Vec<Wr>) -> Translated<Next> {
    second_first(t, bd, lc, pre, true)
}

/// A pair whose second runs first (`run_pair`'s `b_first`: an address-phase second, a soft-dual packet's MAR or a
/// parallel pair's `AADD`, `AMOV`, `AMAR`...): the second runs on the registers before the pair, all its writes the
/// address phase's; the first forms its addresses from the registers before the pair and its execute phase reads the
/// second's writes, unless it is an address-phase row itself, which reads the registers before the pair throughout.
/// A register both write is the interpreter's (a stop in one phase, a tripwire across two).
fn second_first<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, lc: i64, pre: Vec<Wr>, soft: bool) -> Translated<Next> {
    let (a, b) = (&bd.a, bd.b().ok_or(no("a pair without its second"))?);
    let ad_a = !soft && core_x::address_phase_only(a);
    t.m = alloc::vec![Member {
        ad_pre: true,
        ..Member::default()
    }];
    t.cur = 0;
    row_checked(t, b)?;
    let mut mb = core::mem::take(&mut t.m[0]);
    if mb.writes.iter().any(|w| matches!(w, Wr::Mem(..))) || mb.jump.is_some() {
        return Err(no("an address-phase second that writes memory or changes the flow"));
    }
    mb.ad = reg_fields(&mb.writes);
    let view = if ad_a { Vec::new() } else { reg_writes(&mb.writes) };
    t.m = alloc::vec![Member {
        view,
        ad_pre: true,
        writes: pre,
        ..Member::default()
    }];
    row_checked(t, a)?;
    let mut ma = core::mem::take(&mut t.m[0]);
    if ad_a {
        ma.ad = reg_fields(&ma.writes);
    }
    for w in &ma.writes {
        if let Wr::Reg(f, _) = w
            && mb.ad.contains(f)
        {
            return Err(no("a register both members of a pair write (its second first)"));
        }
    }
    if soft && ma.jump.is_some() {
        return Err(no("a flow change in a soft-dual packet"));
    }
    st0_clash(&ma, &mb)?;
    // committed in the phases' order: the second's address phase, then the first
    t.m = alloc::vec![mb, ma];
    commit(t, bd, true, lc)
}
