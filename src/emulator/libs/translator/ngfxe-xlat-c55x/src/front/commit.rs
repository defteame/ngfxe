// SPDX-License-Identifier: MPL-2.0

//! **The commit**: a bundle's held writes made, its counters and cycles, the flow it ends with; a row's operands
//! checked before its semantics (`rows`).

use super::*;

/// A bundle's commit ([`commit_inner`]) and, for a bundle in memory that waits, whether it owes a repeat's set-up
/// fetches (`Lead3::setup_fetches`): [`translate`]'s own loop charges them after it (`FetchState::setup_owed`);
/// anywhere else, or with the bundle's exit already made, it is untranslatable.
pub(super) fn commit<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, two: bool, lc: i64) -> Translated<Next> {
    let next = commit_inner(t, bd, two, lc)?;
    if t.bundle.fetch.costs && t.bundle.fetch.waits && t.setup_due()? {
        if !t.setup_here || !matches!(next, Next::Fall) {
            return Err(no(
                "a repeat set up in memory that waits where its set-up fetches cannot be charged",
            ));
        }
        t.bundle.fetch.setup_owed = true;
    }
    Ok(next)
}

/// **A bundle's own cost class**: the plain one. A member charges a class only with a flow change ([`Jump`]); the
/// flush's class (the cache's `CAEN`/`CAFRZ`/`CACLR` writes) is never charged, since those writes are the
/// interpreter's.
const PLAIN: CostClass = CostClass::Plain;

/// A bundle's commit (nothing before it wrote anything): its held writes made, its counters and its flow change.
fn commit_inner<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>, two: bool, lc: i64) -> Translated<Next> {
    let pair = bd.b();
    // the MPNMC tripwire at a branch (`remember`: an age below Table 2-15's distance counts): guarded
    if t.m.iter().any(|m| m.jump.is_some()) {
        match age_now(t, 2) {
            Val::C(a) if a >= 5 => {}
            Val::C(_) => return Err(no("the MPNMC tripwire at a branch")),
            a @ Val::V(_) => {
                let ok = t.b.ge_s(a, Val::C(5));
                t.guard(ok)?;
            }
        }
    }
    // the BRC tripwire at a loop's last bundle (an age below 3 after it counts), guarded; at both levels' last bundle
    // level 0's too (it counts only when level 1 ends there, so guarding it always leaves the other case to the
    // interpreter)
    let lasts: Vec<usize> = t
        .bundle
        .loop_last
        .into_iter()
        .chain(t.bundle.loop_last0.then_some(0))
        .collect();
    for l in lasts {
        let n = 1 + i64::from(two);
        if t.bundle.brc_set[l] {
            return Err(no("BRC loaded in its loop's last bundle"));
        }
        match age_now(t, l) {
            Val::C(a) if (a + n).min(255) >= 3 => {}
            Val::C(_) => return Err(no("the BRC tripwire at a loop's end")),
            a @ Val::V(_) => {
                let s = t.b.add(a, Val::C(n));
                let ok = t.b.ge_s(s, Val::C(3));
                t.guard(ok)?;
            }
        }
    }
    // a repeat's setup is a flow effect: one a packet (`Exec::jump`, `Exec::set_up_repeat`)
    if t.bundle.repeat_set && t.m.iter().any(|m| m.jump.is_some()) {
        return Err(no("a repeat's setup beside a flow change (the interpreter stops)"));
    }
    // the held memory writes reach distinct words
    let mem: Vec<(Val, Val)> =
        t.m.iter()
            .flat_map(|m| {
                m.writes
                    .iter()
                    .filter_map(|w| if let Wr::Mem(a, v, _) = w { Some((*a, *v)) } else { None })
            })
            .collect();
    for i in 0..mem.len() {
        for j in 0..i {
            let d = t.b.ne(mem[i].0, mem[j].0);
            t.guard(d)?;
        }
    }
    if let Some(why) = t.bundle.mmr_fail.take() {
        return Err(no(why));
    }
    if let Some(why) = t.bundle.io.fail.take() {
        return Err(no(why));
    }
    // `Exec::port_direction`: a read through the write qualifier by an instruction that writes nothing there, or a
    // write through the read qualifier by one that reads nothing there, stops
    let d = t.bundle.io.dir;
    if (d & 4 != 0 && d & 8 == 0) || (d & 2 != 0 && d & 1 == 0) {
        return Err(no(
            "a port qualifier against the access's direction (the interpreter stops)",
        ));
    }
    // a bundle that reaches the I/O space fills no miss (its waits are its accesses' too): its fetch a guard
    if !t.bundle.io.addrs.is_empty() || !t.bundle.io.far_addrs.is_empty() {
        t.fill_to_guard()?;
    }
    t.flush_guards()?;
    // its fetch's misses filled, past every guard and before any write
    t.fill_at_commit();
    // the port writes first: a refusal leaves at the bundle with nothing written
    let ports: Vec<(Val, Val)> =
        t.m.iter()
            .flat_map(|m| m.writes.iter())
            .filter_map(|w| if let Wr::Port(p, v) = w { Some((*p, *v)) } else { None })
            .collect();
    for (p, v) in ports {
        let ok = t.b.var();
        let at = t.op_pc;
        t.b.emit(ngfxe_xlat::ir::Inst::PortWrite {
            ok,
            port: p,
            value: v,
            at,
        });
        t.after_bus_access(ok);
    }
    if !t.bundle.io.addrs.is_empty() || !t.bundle.io.far_addrs.is_empty() {
        t.io_bundles += 1;
        if t.m.iter().any(|m| m.jump.is_some()) || t.bundle.loop_last.is_some() || t.bundle.end_after {
            return Err(no("I/O in a bundle that changes the flow or ends a loop"));
        }
    }
    // ---- the commit: nothing above wrote anything
    // the internal RAM's words the bundle read, counted as the interpreter's bus counts its reads (the memory view's
    // count is state: `lead3.space`); here, past every side exit, so a bundle left to the interpreter counts none
    for k in 0..t.m.len() {
        for i in 0..t.m[k].reads.len() {
            let c = t.m[k].reads[i].1.unwrap_or(Val::C(1));
            t.b.count_val(READS, c);
        }
    }
    let mut st0 = None;
    if t.m.len() == 2 && t.m[0].st0_mask != 0 && t.m[1].st0_mask != 0 {
        // both members wrote ST0's flags (distinct bits): merge
        let pre = t.b.ld(Field::ST0);
        let mut v = pre;
        for k in 0..2 {
            t.cur = k;
            let mine = t.rd(Field::ST0);
            let mask = i64::from(t.m[k].st0_mask);
            let keep = t.b.and(v, Val::C(!mask & 0xFFFF));
            let take = t.b.and(mine, Val::C(mask));
            v = t.b.or(keep, take);
        }
        st0 = Some(v);
    }
    let members = core::mem::take(&mut t.m);
    let mut jump: Option<Jump> = None;
    let mut written = Vec::new();
    for m in &members {
        if m.jump.is_some() {
            jump = m.jump;
        }
        // each field's last write (its own reads saw the earlier ones)
        let last = |f: Field, i: usize| {
            !m.writes
                .get(i + 1..)
                .unwrap_or(&[])
                .iter()
                .any(|w| matches!(w, Wr::Reg(g, _) if *g == f))
        };
        for (i, w) in m.writes.iter().enumerate() {
            match *w {
                Wr::Reg(f, _) if st0.is_some() && f == Field::ST0 => {}
                Wr::Reg(f, v) if last(f, i) => {
                    t.b.st(f, v);
                    written.push(f);
                }
                Wr::Reg(..) | Wr::Port(..) => {}
                Wr::Mem(a, v, None) => {
                    t.b.write(a, v, Acc::BE16);
                    t.b.count(WRITES, 1);
                }
                Wr::Mem(a, v, Some(c)) => {
                    t.b.if_(c, |b| b.write(a, v, Acc::BE16), |_| {});
                    t.b.count_val(WRITES, c);
                }
            }
        }
    }
    if let Some(v) = st0 {
        t.b.st(Field::ST0, v);
        written.push(Field::ST0);
    }
    t.bundle.last_written = written;
    // the P unit's after: the tripwires' memory (`remember`), the INTM window shifted on by the packet
    let n = 1 + i64::from(two);
    remember(t, n);
    match t.b.ld(Field::INTM_WINDOW) {
        Val::C(0) => {}
        Val::C(w) => {
            t.b.st(Field::INTM_WINDOW, Val::C(w >> 1));
            t.bundle.last_written.push(Field::INTM_WINDOW);
        }
        w @ Val::V(_) => {
            let v = t.b.shru(w, 1);
            t.b.st(Field::INTM_WINDOW, v);
            t.bundle.last_written.push(Field::INTM_WINDOW);
        }
    }
    t.b.count(STEPS, 1);
    t.b.count(HITS, t.bundle.fetch.lines);
    t.b.count(INSTR, n);
    t.bundles += 1;
    t.static_cycles.push(0);
    t.instrs += n as u64;
    t.rows.push(bd.a.row);
    if let Some(b) = pair {
        t.rows.push(b.row);
    }
    let Some(j) = jump else {
        let c = cycles_of(&t.opts.cost, PLAIN);
        t.b.count(CYCLES, c);
        note_cycles(t, c);
        if t.bundle.end_after {
            let next = i64::from(t.bundle.next);
            t.b.exit_with(ExitKind::Recheck, Val::C(next), |_| {});
            return Ok(Next::Exit);
        }
        return Ok(Next::Fall);
    };
    if t.bundle.end_after {
        // `RETI` restored what an entry is checked by: a recheck end at the address the stacks held (no loop: the
        // restore's guard holds no repeat)
        if bd.a.row().flow == Flow::Reti && pair.is_none() && j.cond == Val::C(1) {
            // the dearer of the bundle's cost and the flow's, as a taken flow change counts it (below)
            let (cb, cj) = (cycles_of(&t.opts.cost, PLAIN), cycles_of(&t.opts.cost, j.taken));
            let c = cb.max(cj);
            t.b.count(CYCLES, c);
            note_cycles(t, c);
            t.b.exit_with(ExitKind::Recheck, j.target, |_| {});
            return Ok(Next::Exit);
        }
        return Err(no("a flow change in a bundle that ends its block"));
    }
    // a flow change inside a running block repeat: a branch to a static target inside every active level (forward,
    // in a local one) leaves the loop context as it is (`rpt::leave`); a call, a return, another target: not here
    let in_loop = lc as u8 & BLOCK != 0;
    if in_loop {
        let Val::C(tg) = j.target else {
            return Err(no("a flow change inside a block repeat"));
        };
        if t.bundle.loop_last.is_some() || pair.is_some_and(|b| b.row().flow != Flow::Seq) {
            return Err(no("a flow change at a loop's end"));
        }
        if !matches!(bd.a.row().flow, Flow::Jump | Flow::CondJump) {
            return Err(no("a call or return inside a block repeat"));
        }
        let active = innermost(lc as u8).map_or(0, |i| i + 1);
        for l in 0..active {
            let (Some(rsa), Some(rea)) = (t.b.known(Field::RSA[l]), t.b.known(Field::REA[l])) else {
                return Err(no("a block repeat's addresses unknown"));
            };
            if !(rsa <= tg && tg <= rea) {
                return Err(no("a branch out of a block repeat"));
            }
        }
        if Levels::of(lc as u8).ok().and_then(Levels::local).is_some() && tg <= i64::from(bd.a.pc) {
            return Err(no("a branch back in a local loop"));
        }
    }
    let model = t.opts.cost;
    let dear = |c: CostClass| {
        if cycles_of(&model, c) > cycles_of(&model, PLAIN) {
            c
        } else {
            PLAIN
        }
    };
    let (ct, cn) = (cycles_of(&model, dear(j.taken)), cycles_of(&model, dear(j.not_taken)));
    note_cycles(t, ct.max(cn));
    match j.cond {
        Val::C(c) if c != 0 => {
            t.b.count(CYCLES, ct);
            if let Val::C(tg) = j.target
                && !in_loop
            {
                return Ok(Next::Goto(tg as u32));
            }
            t.b.exit_with(ExitKind::End, j.target, |_| {});
            Ok(Next::Exit)
        }
        Val::C(_) => {
            t.b.count(CYCLES, cn);
            Ok(Next::Fall)
        }
        c @ Val::V(_) => {
            t.b.if_(
                c,
                |b| {
                    b.count(CYCLES, ct);
                    b.exit_with(ExitKind::End, j.target, |_| {});
                },
                |_| {},
            );
            t.b.count(CYCLES, cn);
            Ok(Next::Fall)
        }
    }
}

/// The static bundle just committed takes `c` cycles (at most).
fn note_cycles(t: &mut Tx, c: i64) {
    if let Some(x) = t.static_cycles.last_mut() {
        *x = (*x).max(c);
    }
}

/// One instruction's semantics, by its row; a row not here is untranslatable.
pub(super) fn row_checked<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<()> {
    t.op_pc = o.pc;
    let q = o.insn.quals();
    if q.has(Qual::PortRead) || q.has(Qual::PortWrite) {
        if o.dual_code().is_some() {
            return Err(no("a port qualifier on a soft-dual member"));
        }
        if o.mem().is_none() && !o.has(b'm') {
            return Err(no("a port qualifier with no operand it moves (the interpreter stops)"));
        }
    }
    if q.has(Qual::Mmap) && !matches!(o.mem_form(), Some(MemMode::Direct(_))) {
        return Err(no("mmap() on another operand than a direct one"));
    }
    rows::semantics(t, o)
}
