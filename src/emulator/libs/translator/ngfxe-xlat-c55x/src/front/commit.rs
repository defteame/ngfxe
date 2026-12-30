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
        if t.bundle.fetch.plain_cycles.is_some() {
            return Err(no("a plain fetch with a repeat setup"));
        }
        if !t.setup_here || !matches!(next, Next::Fall) {
            return Err(no(
                "a repeat set up in memory that waits where its set-up fetches cannot be charged",
            ));
        }
        t.bundle.fetch.setup_owed = true;
    }
    Ok(next)
}

/// **A bundle's own cost class**: the plain one. A member charges a class with a flow change ([`Jump`]), or the
/// flush's with RETA's store or load (`BundleState::flush`, [`Tx::context_switches`]), with no flow change beside it;
/// the cache's `CAEN`/`CAFRZ`/`CACLR` writes, which flush too, are the interpreter's.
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
        // guarded before the bundle (`loops::loop_end`)
        if t.lasts_ahead {
            continue;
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
    // a flushing bundle's cost is its own class's, not a flow change's: the two together stay the interpreter's
    if t.bundle.flush && t.m.iter().any(|m| m.jump.is_some()) {
        return Err(no("a flow change in a bundle that flushes the pipeline"));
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
    // a copr() bundle reaches neither, and fills no miss either: the coprocessor's call is its first effect
    #[cfg(feature = "copr")]
    if t.bundle.copr.is_some() {
        if !t.bundle.io.addrs.is_empty() || !t.bundle.io.far_addrs.is_empty() {
            return Err(no(
                "a copr() bundle reaching the I/O space or another page's word (the interpreter runs it)",
            ));
        }
        t.fill_to_guard()?;
    }
    t.flush_guards()?;
    // its fetch's misses filled, past every guard and before any write
    t.fill_at_commit();
    // the coprocessor's operation: past every guard, before any write; a refusal (no coprocessor on the bus) leaves at
    // the bundle with nothing done, where the interpreter meets its stop
    #[cfg(feature = "copr")]
    if let Some(h) = t.bundle.copr_held.take() {
        let ok = t.b.var();
        t.b.emit(ngfxe_xlat::ir::Inst::Copr {
            dst: h.x,
            dst2: h.y,
            ok,
            op: h.op,
            a: h.acx,
            b: h.acy,
            c: h.mem,
        });
        let refused = t.b.eqz(Val::V(ok));
        let pc = i64::from(t.bundle.bpc);
        t.b.if_(
            refused,
            |b| {
                b.exit_with(ExitKind::Side, Val::C(pc), |_| {});
            },
            |_| {},
        );
    }
    // the port writes first: a refusal leaves at the bundle with nothing written
    let ports: Vec<(Val, Val)> =
        t.m.iter()
            .flat_map(|m| m.writes.iter())
            .filter_map(|w| if let Wr::Port(p, v) = w { Some((*p, *v)) } else { None })
            .collect();
    for (p, v) in ports {
        let ok = t.b.var();
        // refused, it takes back what the bundle read
        let beside = t.beside_read();
        let at = t.op_pc | beside;
        t.b.emit(ngfxe_xlat::ir::Inst::PortWrite {
            ok,
            port: p,
            value: v,
            at,
        });
        t.after_bus_access(ok);
    }
    // another page's word written, as a port is: a refusal leaves at the bundle with nothing written
    let fars: Vec<(Val, Val, u32)> =
        t.m.iter()
            .flat_map(|m| m.writes.iter())
            .filter_map(|w| match *w {
                Wr::Far(a, v) => Some((a, v, 0)),
                Wr::FarLong(a, v) => Some((a, v, crate::LONG_WORD)),
                _ => None,
            })
            .collect();
    for (a, v, long) in fars {
        let ok = t.b.var();
        let at = t.op_pc | t.beside_read() | long;
        t.b.emit(ngfxe_xlat::ir::Inst::FarWrite {
            ok,
            word: a,
            value: v,
            at,
        });
        t.after_bus_access(ok);
    }
    if !t.bundle.io.addrs.is_empty() || !t.bundle.io.far_addrs.is_empty() {
        t.io_bundles += 1;
        if t.m.iter().any(|m| m.jump.is_some())
            || (t.bundle.loop_last.is_some() && !t.io_at_loop_end())
            || t.bundle.end_after
        {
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
                Wr::Reg(..) | Wr::Port(..) | Wr::Far(..) | Wr::FarLong(..) => {}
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
    if let Some(cycles) = t.bundle.fetch.plain_cycles {
        t.b.count_val(CYCLES, cycles);
        if t.bundle.fetch.plain_bound == 0 {
            // as a miss's, a cost the budget's check did not know: checked again before the next bundle
            t.bundle.fetch.fill_cycles = Some(Val::C(1));
        }
    }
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
        // `Exec::charge`: the dearest class the bundle met
        let c = if t.bundle.flush {
            c.max(cycles_of(&t.opts.cost, CostClass::Flush))
        } else {
            c
        };
        t.b.count(CYCLES, c);
        note_cycles(t, c);
        if t.bundle.end_after {
            let next = i64::from(t.bundle.next);
            // with `link_rechecks`, the entry's checks made here: where they hold, an end a link may follow
            let steady = if t.opts.link_rechecks {
                steady_entry(t)
            } else {
                Val::C(0)
            };
            match steady {
                Val::C(0) => {
                    t.b.exit_with(ExitKind::Recheck, Val::C(next), |_| {});
                }
                Val::C(_) => {
                    t.b.exit_with(ExitKind::End, Val::C(next), |_| {});
                }
                v => {
                    let unsteady = t.b.eqz(v);
                    t.b.if_(
                        unsteady,
                        |b| {
                            b.exit_with(ExitKind::Recheck, Val::C(next), |_| {});
                        },
                        |_| {},
                    );
                    t.b.exit_with(ExitKind::End, Val::C(next), |_| {});
                }
            }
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
    // in a local one) leaves the loop context as it is; one to a target outside some levels ends them, the context
    // written on the taken path (`rpt::leave`); a call, a return, another target: not here. A conditional branch as a
    // loop's last bundle leaves the levels as the loop's decision before it left them (`rpt::loop_end`): its taken
    // path splits by the decision's outcomes, each exit with its context (`ends_at_last`)
    let in_loop = lc as u8 & BLOCK != 0;
    let mut left: Option<i64> = None;
    let mut ends: Vec<u8> = Vec::new();
    if in_loop {
        let Val::C(tg) = j.target else {
            return Err(no("a flow change inside a block repeat"));
        };
        let at_end = t.bundle.loop_last.is_some();
        // the pair's member that changes the flow: on revision 2 a branch may be the second
        let second = pair.map_or(Flow::Seq, |b| b.row().flow);
        let flow = if second == Flow::Seq { bd.a.row().flow } else { second };
        if (second != Flow::Seq && !(t.rev2() && matches!(second, Flow::Jump | Flow::CondJump)))
            || (at_end && (flow != Flow::CondJump || matches!(j.cond, Val::C(c) if c != 0)))
        {
            return Err(no("a flow change at a loop's end"));
        }
        // a call (`flow::save_return`): the loop context saved with the return and cleared, the levels left running
        // for the return to restore; the callee runs outside them
        let call = matches!(flow, Flow::Call | Flow::CondCall) && t.calls_in_loops();
        if !call && !matches!(flow, Flow::Jump | Flow::CondJump) {
            return Err(no("a call or return inside a block repeat"));
        }
        let active = if call {
            0
        } else {
            innermost(lc as u8).map_or(0, |i| i + 1)
        };
        let mut inside = [true; 2];
        for (l, at) in inside.iter_mut().enumerate().take(active) {
            let (Some(rsa), Some(rea)) = (t.b.known(Field::RSA[l]), t.b.known(Field::REA[l])) else {
                return Err(no("a block repeat's addresses unknown"));
            };
            *at = rsa <= tg && tg <= rea;
        }
        let forward = tg > i64::from(bd.a.pc);
        if call {
            // nothing left: the context goes with the return
        } else if at_end {
            // C54CM's loops are BRAF's (`rpt::loop_end`'s other path)
            if t.mode(Mode::C54cm)? {
                return Err(no("a flow change at a loop's end"));
            }
            ends = ends_at_last(lc as u8, t.bundle.loop_last0, inside, forward).map_err(no)?;
            // each outcome leaves external levels alone: the context is unknown to the builder past the jump, but no
            // single repeat was set up (`Tx::setup_due` still asks the queue)
            if t.bundle.fetch.plain_cycles.is_some() && pair.is_none() && !t.bundle.repeat_set && lc as u8 & SINGLE == 0
            {
                t.bundle.no_setup = true;
            }
        } else if let Some(code) = leave_levels(lc as u8, inside, forward).map_err(no)? {
            // C54CM's loops are BRAF's: `rpt::leave` leaves the context alone
            if t.mode(Mode::C54cm)? {
                return Err(no("a branch out of a block repeat under C54CM"));
            }
            left = Some((lc & !i64::from(BLOCK)) | i64::from(code));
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
            // a call inside a loop is followed too: the callee runs with no loop context (the call cleared it)
            if let Val::C(tg) = j.target
                && (!in_loop || (t.calls_in_loops() && matches!(bd.a.row().flow, Flow::Call | Flow::CondCall)))
            {
                return Ok(Next::Goto(tg as u32));
            }
            t.b.exit_with(ExitKind::End, j.target, |b| {
                // the levels the branch ended (`rpt::leave`)
                if let Some(c) = left {
                    b.st(Field::LOOP_CTX, Val::C(c));
                }
            });
            Ok(Next::Exit)
        }
        Val::C(_) => {
            t.b.count(CYCLES, cn);
            Ok(Next::Fall)
        }
        c @ Val::V(_) => {
            let decided = (t.bundle.loop_on, t.bundle.loop_on0);
            t.b.if_(
                c,
                |b| {
                    b.count(CYCLES, ct);
                    if ends.is_empty() {
                        b.exit_with(ExitKind::End, j.target, |b| {
                            // the levels the branch ended (`rpt::leave`)
                            if let Some(c) = left {
                                b.st(Field::LOOP_CTX, Val::C(c));
                            }
                        });
                    } else {
                        taken_at_end(b, j.target, &ends, decided);
                    }
                },
                |_| {},
            );
            t.b.count(CYCLES, cn);
            Ok(Next::Fall)
        }
    }
}

/// The taken branch at a loop's last bundle (`ends_at_last`): an exit to `target` on each outcome of the loop's decision
/// (`decided`: whether the innermost level goes on; at both levels' last bundle, whether level 0 goes on as level 1
/// ends), each writing the loop context that outcome leaves.
fn taken_at_end(b: &mut Builder, target: Val, ends: &[u8], decided: (Option<Val>, Option<Val>)) {
    let exit = |b: &mut Builder, ctx: u8| {
        b.exit_with(ExitKind::End, target, |b| b.st(Field::LOOP_CTX, Val::C(i64::from(ctx))));
    };
    match (ends, decided) {
        (&[going, ended], (Some(on), _)) => b.if_(on, |b| exit(b, going), |b| exit(b, ended)),
        (&[going, going0, ended], (Some(on), Some(on0))) => b.if_(
            on,
            |b| exit(b, going),
            |b| b.if_(on0, |b| exit(b, going0), |b| exit(b, ended)),
        ),
        _ => unreachable!("a loop's last bundle with its decision: {ends:?}"),
    }
}

/// The static bundle just committed takes `c` cycles (at most).
fn note_cycles(t: &mut Tx, c: i64) {
    if let Some(x) = t.static_cycles.last_mut() {
        *x = (*x).max(c + t.bundle.fetch.plain_bound);
    }
}

/// One instruction's semantics, by its row; a row not here is untranslatable.
pub(super) fn row_checked<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<()> {
    t.op_pc = o.pc;
    // a copr() bundle's member: its part in the operation, in place of its row's semantics (`copr::member`)
    #[cfg(feature = "copr")]
    if let Some((c, first)) = t.bundle.copr {
        return rows::copr_member(t, o, usize::from(rows::copr_place(o) != first), &c);
    }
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

/// The entry's checks (`key::entry_state`) on the state a bundle leaves, for [`FrontOptions::link_rechecks`]: not 0 where
/// a block may be entered at the next bundle. The boundary's lines are as the chain found them, so the boundary is
/// quiet where no interrupt is pending and enabled, or INTM masks it with no change still on its way
/// (`ngfxe_cpu_c55x::xlat::boundary_quiet`, its lines unchanged). A block is entered only where every check holds, and
/// within it nothing but its own stores changes these fields: a check over fields the block never wrote holds still,
/// so only those over a field it wrote are made.
fn steady_entry(t: &mut Tx) -> Val {
    let wrote = |t: &Tx, fs: &[Field]| fs.iter().any(|f| t.b.is_dirty(*f));
    let layout = t.opts.model.status();
    let st_of = |m: Mode| match status::place(layout, m) {
        Place::At { reg, bit } => Some((Field::ST[usize::from(reg)], bit)),
        Place::Fixed(_) => None,
    };
    let field_bit = |t: &mut Tx, at: Option<(Field, u8)>| -> Val {
        let Some((f, bit)) = at else { return Val::C(0) };
        let s = t.rd(f);
        let v = t.b.shru(s, i64::from(bit));
        t.b.and(v, Val::C(1))
    };
    let mut ok = Val::C(1);
    // revision 2's C54x-compatible mode off
    if t.rev2() {
        let c54 = st_of(Mode::C54cm);
        if c54.is_some_and(|(f, _)| wrote(t, &[f])) {
            let v = field_bit(t, c54);
            let z = t.b.eqz(v);
            ok = t.b.and(ok, z);
        }
    }
    // no conditional single repeat running, no repeat set up, not idle, no NMI waiting
    if wrote(t, &[Field::LOOP_CTX]) {
        let lc = t.rd(Field::LOOP_CTX);
        let lc = t.b.and(lc, Val::C(i64::from(SINGLE | COND)));
        let n = t.b.ne(lc, Val::C(i64::from(SINGLE | COND)));
        ok = t.b.and(ok, n);
    }
    for f in [Field::RPT_NEW, Field::IDLE, Field::NMI_PENDING] {
        if wrote(t, &[f]) {
            let v = t.rd(f);
            let z = t.b.eqz(v);
            ok = t.b.and(ok, z);
        }
    }
    // the tripwires' memory of BRC0, BRC1 and MPNMC up to date
    for (seen, now) in [(Field::BRC_SEEN0, Field::BRC0), (Field::BRC_SEEN1, Field::BRC1)] {
        if wrote(t, &[seen, now]) {
            let (a, b) = (t.rd(seen), t.rd(now));
            let e = t.b.eq(a, b);
            ok = t.b.and(ok, e);
        }
    }
    let mpnmc = st_of(Mode::Mpnmc);
    if wrote(t, &[Field::MPNMC_SEEN]) || mpnmc.is_some_and(|(f, _)| wrote(t, &[f])) {
        let mp = field_bit(t, mpnmc);
        let seen = t.rd(Field::MPNMC_SEEN);
        let e = t.b.eq(seen, mp);
        ok = t.b.and(ok, e);
    }
    // both stack pointers written
    for f in [Field::SP_INIT, Field::SSP_INIT] {
        if wrote(t, &[f]) {
            let v = t.rd(f);
            let n = t.b.ne(v, Val::C(0));
            ok = t.b.and(ok, n);
        }
    }
    // the boundary quiet: no enabled interrupt pending, or INTM set with its window empty
    let intm = st_of(Mode::Intm);
    let fields = [Field::IFR0, Field::IER0, Field::IFR1, Field::IER1, Field::INTM_WINDOW];
    if wrote(t, &fields) || intm.is_some_and(|(f, _)| wrote(t, &[f])) {
        let p0 = {
            let (f, e) = (t.rd(Field::IFR0), t.rd(Field::IER0));
            t.b.and(f, e)
        };
        let p1 = {
            let (f, e) = (t.rd(Field::IFR1), t.rd(Field::IER1));
            t.b.and(f, e)
        };
        let pending = t.b.or(p0, p1);
        let none = t.b.eqz(pending);
        let masked = field_bit(t, intm);
        let w = t.rd(Field::INTM_WINDOW);
        let empty = t.b.eqz(w);
        let masked = t.b.and(masked, empty);
        let quiet = t.b.or(none, masked);
        ok = t.b.and(ok, quiet);
    }
    ok
}
