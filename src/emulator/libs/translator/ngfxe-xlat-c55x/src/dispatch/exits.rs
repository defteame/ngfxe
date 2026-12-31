// SPDX-License-Identifier: MPL-2.0

//! **A variant's run and its exit**: one call of the executor from a block's start or a resume point, and its outcome
//! (the exit's counts and pc, the block a link in the code left in, the tripwires' ages, the fills taken back), with the
//! heuristics over the block the dispatcher entered (a useless block, a resume point closed).

use super::*;
use crate::frame::{HITS, READS, WRITES};
use ngfxe_xlat::frame::{CYCLES, INSTR, NCTR, STEPS};

/// The cycles an uncached fetch of one to four words waits at `clock`, `ticks` a word, 16 bits each
/// ([`crate::frame::Part::fetch_cycles`]): each whole fetch rounded once, as the interpreter rounds it; 0 for one that
/// does not fit, which the blocks leave to the interpreter.
#[inline(never)]
fn plain_fetch_cycles(clock: &ngfxe_cpu_c55x::Clock, ticks: u32) -> u64 {
    let mut packed = 0;
    for i in 0..4 {
        let n = clock.cycles_of_whole(u64::from(ticks) * (i + 1));
        packed |= u64::from(u16::try_from(n).unwrap_or(0)) << (16 * i);
    }
    packed
}

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// **A run's fills taken back**: the frame's miss counts and the mirror's blocks the fills changed go to the core's
    /// cache (`Lead3::take_fills`) and the frame's counts are zeroed, so the mirror and the cache agree again.
    pub(super) fn fills_back<B: C55xBus>(&mut self, core: &mut Lead3<B>) {
        let f = ngfxe_cpu_c55x::xlat::Fetch {
            hits: 0,
            ..self.frame.guest.fills
        };
        let mut blocks = core::mem::take(&mut self.filled);
        blocks.clear();
        for (w, bits) in self.frame.guest.filled_blocks.iter_mut().enumerate() {
            let mut b = core::mem::take(bits);
            while b != 0 {
                let i = w * 64 + b.trailing_zeros() as usize;
                b &= b - 1;
                blocks.push((i as u8, self.frame.guest.ctag[i], self.frame.guest.cvalid[i]));
            }
        }
        core.take_fills(&f, &blocks);
        self.filled = blocks;
        self.frame.guest.fills = ngfxe_cpu_c55x::xlat::Fetch::default();
        self.cache_seen = core.icache().changes;
        self.stats.fills += f.misses;
    }

    /// Runs variant `r` from its entry `at` (0 its start, `n` its `n`-th resume point) with budget `left`, the step's
    /// edge `edge_left` of it away (a block its code links to that reaches the I/O space is entered only before it).
    /// Out of line (inlined into the chain's loop the dispatcher ran ~2 % slower).
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub(super) fn run_variant<B: C55xBus + Ram>(
        &mut self,
        r: Ref,
        at: u16,
        core: &mut Lead3<B>,
        bus: &mut B,
        left: u64,
        edge_left: u64,
        writes: Option<&mut Vec<u32>>,
        linked: bool,
    ) -> Run {
        let epoch = self.epoch.writes;
        debug_assert_ne!(epoch, crate::cache::UNVERIFIED, "entered before the first sync");
        // a resume point's own part: what the bundles before it ran (taken off the counts after the run; the budget is
        // raised by it, as the block's checks count from its start); its state is checked when a link led here
        let mut owed = [0i64; NCTR];
        if at != 0 {
            let Some(v) = self.cache.get(r) else {
                return Run::Stale;
            };
            let Some(Some(p)) = v.resumes.get(usize::from(at) - 1) else {
                return Run::Stale;
            };
            if linked {
                let regs = core.regs();
                let checked = p
                    .checks
                    .iter()
                    .all(|&(f, x)| crate::field::get(regs, &self.frame, f) == x);
                if !checked || !holds(&self.frame, &p.fetched) {
                    if self.opts.diag_ends {
                        // a diagnostic: which of a resume point's conditions refused
                        let w = if checked {
                            "a resume point's cache blocks not held"
                        } else {
                            "a resume point's checks of the state"
                        };
                        *self.census.refused_fields.entry(w).or_insert(0) += 1;
                    }
                    return Run::NotVariant;
                }
            }
            owed = p.counts;
        }
        match self.cache.get(r) {
            None => return Run::Stale,
            Some(v) if v.need_at(at).is_none_or(|n| u64::from(n) > left) => return Run::NoRoom,
            Some(v) if v.verified != epoch => {
                // the code may have changed since its bytes were last found unchanged: hash them again
                let (span, hash) = (v.span.clone(), v.hash);
                let Some(now) = quiet_hash(bus, &span) else {
                    // its bytes cannot be read now without a trace: the interpreter runs them meanwhile
                    return Run::Loud;
                };
                self.stats.verified += 1;
                if now != hash {
                    self.stats.dropped += 1;
                    self.cache.dropped_content += 1;
                    self.cache.drop_variant(r, true);
                    self.drop_links();
                    return Run::Stale;
                }
                if let Some(v) = self.cache.get_mut(r) {
                    v.verified = epoch;
                }
                self.first_used(r);
            }
            Some(_) => {}
        }
        // an executor that compiles in batches or elsewhere may not have the code yet: the interpreter runs meanwhile
        if let Some(v) = self.cache.get(r)
            && !self.exec.ready(&v.code)
        {
            return Run::Pending;
        }
        // the code is ready: fill the handle of the entry record the chain came by
        if self.fill_handle != usize::MAX {
            let i = core::mem::replace(&mut self.fill_handle, usize::MAX);
            if (at == 0 || self.opts.look_far)
                && let (Some(s), Some(v)) = (self.recs.get(i), self.cache.get(r))
                && s.seen() == Seen::Block(r, at)
            {
                let h = u32::try_from(self.exec.handle(&v.code)).unwrap_or(0);
                if let Some(s) = self.recs.get_mut(i) {
                    s.handle = h;
                }
            }
        }
        debug_assert!(
            !linked || entry_state(self.opts.front.model, core.regs(), core.boundary_lines(bus)).is_ok(),
            "a linked entry outside the steady state"
        );
        // the hot path: one look at the variant -- its code run, its exit's kind and link, its counts
        let first_only = self.first_only();
        let frame = &mut *self.frame;
        let unit = match self.opts.front.unit {
            front::Unit::Bundles => STEPS,
            front::Unit::Cycles => CYCLES,
        };
        frame.head.start_run(
            left.wrapping_add(owed[unit] as u64),
            edge_left.wrapping_add(owed[unit] as u64),
            u64::from(at),
        );
        // the core's clock, a fill's waits in cycles; where the run may cross the machine's step itself, its limit, the
        // clock at its start and the counter's start
        {
            let c = core.clock();
            if self.opts.front.bus.has(front::BusRules::PLAIN_FETCH)
                && let Some((_, _, ticks)) = B::PLAIN_FETCH
                && (frame.guest.fetch_word_ticks != ticks || frame.guest.clock != (c.num, c.den))
            {
                frame.guest.fetch_word_ticks = ticks;
                frame.guest.fetch_cycles = plain_fetch_cycles(c, ticks);
            }
            frame.guest.clock = (c.num, c.den);
            frame.guest.cross = crate::frame::Cross {
                limit: if unit == CYCLES { self.cross_limit } else { 0 },
                local: c.local,
                frac: c.frac,
                base: owed[unit] as u64,
                crossed: 0,
            };
        }
        // the tripwires' ages as the run's instructions make them: their bases, a resume point's own part taken off as
        // its counts are (the block's code counts from its start)
        let owed_instr = owed[INSTR];
        {
            let f = &core.regs().flow;
            frame.head.ages = [
                i64::from(f.brc_age[0]) - owed_instr,
                i64::from(f.brc_age[1]) - owed_instr,
                i64::from(f.mpnmc_age) - owed_instr,
            ];
        }
        let Some(v) = self.cache.get(r) else {
            return Run::Stale;
        };
        let (mut site, mut port_wait) = (0u16, 0u64);
        // the run loop's lookup over the entry records, where the blocks' code follows links
        let looker = Looker {
            cache: &self.cache,
            recs: &self.recs,
            first: Found::of((r, at)),
            writes: epoch,
            unit,
            far: self.opts.look_far,
            first_only,
            found: core::cell::Cell::new(0),
            aside: core::cell::Cell::new(0),
        };
        let lookup = self.exec_chains && self.opts.chain && self.opts.links_in_code;
        {
            let exec = &mut self.exec;
            let regs = core.regs_mut();
            let mut writes = writes;
            bus.with_parts(&mut |mem, ports| {
                let n = mem.len().min(R::WINDOW_BYTES);
                site = exec.run(
                    &v.code,
                    &mut Ctx {
                        regs: &mut *regs,
                        mem: &mut mem[..n],
                        frame: &mut *frame,
                        ports: &mut *ports,
                        writes: writes.as_deref_mut(),
                        lookup: if lookup { Some(&looker) } else { None },
                    },
                );
                port_wait = ports.take_wait();
            });
        }
        // under the far-write rule, a page a block's far write found no slot for (`Part::far_wanted`, the write
        // refused): given its slot with the core's decoded-code bits there, for the next run
        if self.opts.front.bus.has(front::BusRules::FAR_WRITES) && frame.guest.far_wanted != 0 {
            let p = core::mem::take(&mut frame.guest.far_wanted);
            frame.guest.far_page(p, core.code_pages());
        }
        self.stats.lookups += looker.found.get();
        self.stats.side_follows += looker.aside.get();
        self.stats.side_looks += looker.aside.get();
        // where the run ended: the block entered or, when the blocks' code followed links, the last one a link led to
        // (every link set in the code is one of `tokens`)
        let hops = frame.head.hops;
        // the block that left, from the frame (`Frame::last` and its entry), else by the last link's token, read only
        // where the block refused the state (its link unset)
        let (last, via) = if hops != 0 && frame.head.last != 0 {
            ((Ref::from_bits(frame.head.last), frame.head.entry as u16), None)
        } else {
            match frame.head.link {
                0 => ((r, at), None),
                k => match self.tokens.get((k - 1) as usize) {
                    Some(&(f, s, t)) => (t, Some((f, s))),
                    None => unreachable!("a link in the code the dispatcher did not set"),
                },
            }
        };
        let Some(lv) = self.cache.get(last.0) else {
            unreachable!("a link in the code to a block that is gone");
        };
        // the exit's own part: its pc when a constant, and the counters' straight-line part since they were last
        // materialised (`ExitSite::counts`) less what the first block's entry owed (a chain's counters run on from
        // block to block, each link taking off its target's); what the counters come to is kept as it is written: read
        // back from the frame in pairs it would wait for these very writes
        let mut ran = [0; NCTR];
        let kind = match lv.exits.get(usize::from(site)) {
            Some(e) => {
                if let Some(pc) = e.pc {
                    core.regs_mut().pc = pc;
                }
                let c = &e.counts;
                let n = |i: usize| u64::from(c[i]).wrapping_sub(owed[i] as u64);
                for (i, (ctr, ran)) in frame.head.counters.iter_mut().zip(&mut ran).enumerate() {
                    *ctr = ctr.wrapping_add(n(i));
                    *ran = *ctr;
                }
                if self.opts.diag_sides && e.kind == ExitKind::Side {
                    // bit 0: a block that reaches the I/O space; bit 1: at the first bundle of a block the
                    // dispatcher entered (what makes a block useless)
                    let why = lv.exit_whys.get(usize::from(site)).copied().flatten();
                    let flags = u8::from(lv.io) | u8::from(hops == 0 && ran[STEPS] == 0) << 1;
                    let k = why.map_or(0, |a| core::ptr::from_ref(a) as usize) ^ usize::from(flags);
                    self.sides.entry(k).or_insert((why, flags, 0)).2 += 1;
                }
                e.kind
            }
            None => {
                ran = frame.head.counters;
                ExitKind::Variant
            }
        };
        let last_pc = lv.pc;
        let [steps, instr, cycles, hits] = [STEPS, INSTR, CYCLES, HITS].map(|i| ran[i]);
        // the steps the run crossed itself; the frame holds the chain's edge, from the run's start
        let crossed = frame.guest.cross.crossed;
        let edge_after = (crossed != 0).then(|| frame.head.edge.wrapping_sub(owed[unit] as u64));
        self.stats.crossed += crossed;
        // the ages written back: each its base plus the instructions the run counted (with those its entry owed),
        // capped
        {
            let age = |k: usize| frame.head.age(k, owed_instr as u64) as u8;
            let f = &mut core.regs_mut().flow;
            f.brc_age = [age(0), age(1)];
            f.mpnmc_age = age(2);
        }
        let (reads, writes) = (ran[READS], ran[WRITES]);
        if reads | writes != 0 {
            bus.counted(reads, writes);
        }
        self.stats.entries += 1 + hops;
        self.stats.linked += hops + u64::from(linked);
        self.stats.hops += hops;
        if at != 0 {
            self.stats.resumed += 1;
        }
        // the ends the code followed links from, and the exit the run left at
        self.stats.exits[1] += hops;
        self.stats.exits[match kind {
            ExitKind::Variant => 0,
            ExitKind::End | ExitKind::Recheck => 1,
            ExitKind::Side => 2,
        }] += 1;
        let mut stop = false;
        let mut refused = Found::NONE;
        if kind == ExitKind::Variant {
            if hops == 0 {
                return Run::NotVariant;
            }
            // a link in the code led to a block whose entry checks refused the state: nothing of it ran and the core
            // stands at its start; the link (the last link's token) is dropped in the dispatcher and in the code
            core.regs_mut().pc = last_pc;
            let via = via.or_else(|| match self.frame.head.link {
                0 => None,
                k => self.tokens.get((k - 1) as usize).map(|&(f, s, _)| (f, s)),
            });
            if let Some((f, s)) = via {
                self.unlink(f, s, last);
            }
            refused = via.map_or(Found::NONE, Found::of);
            stop = true;
        }
        // the heuristics over the block the dispatcher entered: a resume point or block that leaves at its first bundle
        // in most of its runs (a run that followed a link ran more than its first bundle); not in a run apart, where a
        // block leaves at its first write into each granule the run has not saved yet, which says nothing of the block,
        // nor for a leave while words are watched: the block runs again once others are
        let mut close = false;
        let useless = if self.private.is_some() || steps == 0 && !self.watched.is_empty() {
            false
        } else if hops != 0 {
            if at == 0
                && let Some(v) = self.cache.get_mut(r)
            {
                v.runs += 1;
                v.trial && self.tried_useless(r)
            } else {
                false
            }
        } else if at != 0 {
            // such a resume point is closed: the dispatcher makes a block there, or gives the pc up, as at any block's
            // start
            let Some(c) = self
                .cache
                .get_mut(r)
                .and_then(|v| v.resume_runs.get_mut(usize::from(at) - 1))
            else {
                return Run::Stale;
            };
            c.0 += 1;
            if steps == 0 {
                c.1 += 1;
            }
            if c.1 >= 32 && c.1 * 2 > c.0 {
                close = true;
            }
            false
        } else {
            let Some(v) = self.cache.get_mut(r) else {
                return Run::Stale;
            };
            v.runs += 1;
            if steps == 0 {
                v.zero = v.zero.saturating_add(1);
            }
            if self.opts.close_trial {
                self.tried_useless(r)
            } else {
                v.zero >= close::EARLY && u64::from(v.zero) * 2 > v.runs
            }
        };
        // the waits a block's port accesses met: a block leaves after a bundle whose access waited, so they are one
        // bundle's, rounded once as the interpreter rounds a bundle's
        let wait = port_wait + bus.take_wait();
        let waited = if wait == 0 { 0 } else { core.clock().cycles_of(wait) };
        core.retire(instr, cycles + waited);
        // the lines the blocks' fetches found (every line of every bundle run, less those the fills missed), then the
        // fills taken back
        let misses = self.frame.guest.fills.misses;
        debug_assert!(hits >= misses, "a fill's lines counted with its bundle's");
        if hits != misses {
            core.fetched(hits - misses);
        }
        if misses != 0 {
            self.fills_back(core);
        }
        let spent = match self.opts.front.unit {
            front::Unit::Bundles => steps,
            front::Unit::Cycles => cycles + waited,
        };
        self.stats.steps += steps;
        self.stats.instrs += instr;
        if close {
            self.cache.close_resume(r, at);
            self.unlink_into((r, at));
        }
        if useless {
            // dropped, its (pc, key) remembered as refused: no block is made there again while the slot holds it
            if let Some((pc, key)) = self.cache.get(r).map(|v| (v.pc, v.key)) {
                let seen = self.failed(USELESS);
                self.put_entry(pc, key, seen);
                self.useless.insert((pc, key.hash()), self.epoch.writes as u32);
            }
            // the links into it go first (the ones from it go with its code), the others stay
            self.unlink_variant(r);
            self.cache.drop_useless(r);
        }
        Run::Ran {
            steps,
            spent,
            site,
            last: if hops != 0 { Found::of(last) } else { Found::NONE },
            stop,
            refused,
            edge: edge_after,
        }
    }
}
