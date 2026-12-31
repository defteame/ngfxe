// SPDX-License-Identifier: MPL-2.0

//! **The run loop**: the dispatcher's entries ([`Dispatcher::try_run`], [`Dispatcher::try_run_to`],
//! [`Dispatcher::run`]) and a chain of blocks.

use super::*;

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// Runs translated blocks from where the core stands within `budget` ([`front::FrontOptions::unit`]). Returns the
    /// bundles run; the caller steps the interpreter when none ran. `writes`, when given, collects every data word a
    /// block wrote (the lockstep's memory comparison).
    ///
    /// # Errors
    /// The reason no block ran.
    pub fn try_run<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        budget: u64,
        writes: Option<&mut Vec<u32>>,
    ) -> Result<u64, &'static str> {
        self.chain(core, bus, Budget::Units(budget, budget), writes, None)
    }

    /// **Run-ahead's entry** (`docs/architecture/processors-and-dsp.md#the-code-translator`): [`Dispatcher::try_run`]
    /// within the run's `limit` and the current step's `edge` (`edge` ≤ `limit`), local times in master ticks, with the
    /// budget in cycles. Every bundle starts before `limit`, as in the interpreter's run; a block that reaches the I/O
    /// space, and every block after it, stays before `edge`, so its accesses fall in the interpreter's step. The caller
    /// then crosses steps and asks whether to yield as after an interpreted bundle.
    ///
    /// # Errors
    /// The reason no block ran; a translator whose budget counts bundles.
    pub fn try_run_to<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        limit: u64,
        edge: u64,
        writes: Option<&mut Vec<u32>>,
    ) -> Result<u64, &'static str> {
        if self.opts.front.unit != front::Unit::Cycles {
            return Err("a budget in bundles: run-ahead's entry counts cycles");
        }
        if limit <= core.clock().local {
            self.note("no budget");
            return Err("no budget");
        }
        // cycles (two divisions) only once a block is found to run
        self.chain(core, bus, Budget::Ticks(limit, edge), writes, None)
    }

    /// [`Dispatcher::try_run`] with `edge` (≤ `budget`) for blocks that reach the I/O space and those after one. Out of
    /// line, so its frame is set up only for an offer past the cold filter's quick refusal.
    #[inline(never)]
    pub(super) fn chain<B: C55xBus + Ram + 'static>(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        budget: Budget,
        mut writes: Option<&mut Vec<u32>>,
        pre: Option<&Pre>,
    ) -> Result<u64, &'static str> {
        if let Budget::Units(0, _) = budget {
            self.note("no budget");
            return Err("no budget");
        }
        let r = self.first(core, bus, pre);
        let r = match r {
            Ok(r) => r.entry(),
            Err(why) => {
                self.note(why);
                self.census_offer(why, core, bus);
                return Err(why);
            }
        };
        let ticks = match budget {
            Budget::Ticks(limit, edge) => Some((limit, edge.min(limit))),
            Budget::Units(..) => None,
        };
        let (budget, mut edge) = match budget {
            Budget::Units(b, e) => (b, e),
            Budget::Ticks(limit, edge) => {
                let clock = core.clock();
                let budget = clock.cycles_until(limit);
                // the edge at the limit (a run that may cross the steps): the same cycles, one division saved
                (
                    budget,
                    if edge >= limit {
                        budget
                    } else {
                        clock.cycles_until(edge)
                    },
                )
            }
        };
        let (mut done, mut used) = (0u64, 0u64);
        let mut cap = budget;
        let first_only = self.first_only();
        self.cross_limit = match ticks {
            Some((limit, _)) if first_only => limit,
            _ => 0,
        };
        let mut linked = false;
        let mut from: Option<(Ref, u16)> = None;
        // this chain's lookups after a refusal
        let mut relinks = 0u8;
        let (mut r, mut at) = r;
        let mut why = "a block left at its first bundle (a side exit)";
        // how this chain ended, for the census of chain starts
        let mut end: CensusStart;
        loop {
            // with first-bundle I/O, entered at its start only before the edge (a resume point reaches none); else it
            // and every block after it are held to the edge
            let io = self.cache.get(r).is_some_and(|v| v.io) && !(first_only && at != 0);
            if io && first_only {
                // past the step's edge, first cross into the next bundle's step as the core's run would
                // (`Lead3::run_ahead_with`), when the bus lets it
                if used >= edge
                    && let Some((limit, _)) = ticks
                    && done != 0
                    && !bus.yield_after_step()
                    && core.clock().local < limit
                    && let Some(e) = bus.cross_step(core.clock().local)
                {
                    edge = used + core.clock().cycles_until(e.min(limit));
                    self.stats.crossed += 1;
                }
                if used >= edge {
                    self.stats.ends[12] += 1;
                    end = (ENDS[12], "");
                    why = "a block that reaches the I/O space past the step's edge";
                    break;
                }
            } else if io {
                cap = cap.min(edge);
            }
            let left = cap.saturating_sub(used);
            let edge_left = edge.saturating_sub(used);
            match self.run_variant(r, at, core, bus, left, edge_left, writes.as_deref_mut(), linked) {
                Run::Ran {
                    steps,
                    spent,
                    site,
                    last,
                    stop,
                    refused,
                    edge: crossed,
                } => {
                    // the run crossed the step itself: take the new edge
                    if let Some(e) = crossed {
                        edge = used.wrapping_add(e);
                    }
                    done += steps;
                    used += spent;
                    // set the dispatcher's link just followed in the code too
                    if linked && let Some((p, s)) = from {
                        self.link_in_code(p, s, (r, at));
                    }
                    // the code's chain ended in another block: go on from there, asking the bus after it if it reaches
                    // the I/O space at any entry (a single repeat reaches I/O past the first bundle, even from a
                    // resume point)
                    let last = last.get();
                    if let Some(l) = last {
                        r = l.0;
                    }
                    let io = io || self.cache.get(r).is_some_and(|v| v.io);
                    // a link in the code led to a target that refused the state: find the successor again
                    self.census.relink_code = true;
                    if stop
                        && let Some((f, s)) = refused.get()
                        && let Some(n) = self.relink(
                            f,
                            s,
                            last.unwrap_or((r, 0)),
                            &mut relinks,
                            cap.saturating_sub(used),
                            core,
                            bus,
                        )
                    {
                        from = Some((f, s));
                        (r, at) = n.entry();
                        linked = true;
                        continue;
                    }
                    if stop {
                        why = "not this variant (its entry checks)";
                        self.stats.ends[7] += 1;
                        end = (ENDS[7], "at a link in the code");
                        break;
                    }
                    if steps == 0 && done == 0 {
                        // which exit: the entry checks' (site 0) or a guard's
                        if site == 0 {
                            why = "not this variant (its entry checks)";
                        } else if self
                            .cache
                            .get(r)
                            .is_some_and(|v| v.exits.get(usize::from(site)).is_some_and(|e| e.kind == ExitKind::Side))
                        {
                            why = "a block left at its first bundle (a side exit)";
                        } else {
                            why = "a block left at its first bundle (an end)";
                        }
                    }
                    if !self.opts.chain || steps == 0 {
                        self.stats.ends[11] += 1;
                        end = (ENDS[11], "");
                        break;
                    }
                    // a block that met an event: the bus may want the core back now (`yield_after_step`), as the
                    // interpreter asks after each bundle
                    if io && bus.yield_after_step() {
                        self.stats.ends[6] += 1;
                        end = (ENDS[6], "");
                        break;
                    }
                    // the exit's link, else found or made now
                    let before = self
                        .opts
                        .diag_ends
                        .then(|| self.cache.get(r).and_then(|v| v.exits.get(usize::from(site))?.link));
                    let next = self.next_linked(r, site, cap.saturating_sub(used), core, bus);
                    match next {
                        Some(n) => {
                            let n = n.entry();
                            if let Some(before) = before {
                                let w = self.why_followed(r, site, n, before, used >= edge);
                                *self.followed.entry(w).or_insert(0) += 1;
                            }
                            from = Some((r, site));
                            (r, at) = n;
                            linked = true;
                        }
                        None => {
                            // why (lookups only with the diagnostic; else counted as an end with no block)
                            let k = if self.opts.diag_ends {
                                self.why_unlinked(r, site, cap.saturating_sub(used))
                            } else {
                                4
                            };
                            self.stats.ends[k] += 1;
                            end = (ENDS[k], "");
                            if k == 2 && self.opts.diag_ends {
                                // an end at a computed pc: why no block there
                                let w = self.why_none(core.regs().pc);
                                *self.census.computed_whys.entry(w).or_insert(0) += 1;
                                end.1 = w;
                            }
                            if k == 4 && self.opts.diag_ends {
                                let pc = self.cache.get(r).and_then(|v| v.exits.get(usize::from(site))?.pc);
                                let w = pc.map_or("?", |pc| self.why_none(pc));
                                *self.end_whys.entry(w).or_insert(0) += 1;
                                end.1 = w;
                                if let Some(pc) = pc {
                                    self.diag_key(r, site, pc, core);
                                    if let Some(c) = self.census_line(w, pc, core, bus) {
                                        *self.census.end_rows.entry(c).or_insert(0) += 1;
                                    }
                                }
                            }
                            break;
                        }
                    }
                }
                Run::NotVariant => {
                    // a followed link's target refused the state: drop the link, find the successor again
                    self.census.relink_code = false;
                    if linked && let Some((p, site)) = from {
                        self.unlink(p, site, (r, at));
                        if let Some(n) =
                            self.relink(p, site, (r, at), &mut relinks, cap.saturating_sub(used), core, bus)
                        {
                            (r, at) = n.entry();
                            continue;
                        }
                    }
                    why = "not this variant (its entry checks)";
                    self.stats.ends[7] += 1;
                    end = (
                        ENDS[7],
                        if linked && self.opts.diag_ends {
                            self.census.relink_why
                        } else if linked {
                            "at a link the dispatcher followed"
                        } else {
                            "at the chain's first block"
                        },
                    );
                    // unlinked above: the dispatcher finds the right variant next time
                    break;
                }
                Run::Stale => {
                    why = "its program bytes changed";
                    self.stats.ends[10] += 1;
                    end = (ENDS[10], "");
                    break;
                }
                Run::NoRoom => {
                    why = "the budget shorter than its first segment";
                    self.stats.ends[8] += 1;
                    end = (ENDS[8], "");
                    // a resume point found by the dispatcher: make a block here next time
                    if at != 0 && !linked {
                        let regs = core.regs();
                        let (pc, key) = (regs.pc, Key::of(regs));
                        self.put_entry(pc, key, Seen::Direct);
                    }
                    break;
                }
                Run::Pending => {
                    why = "its code not compiled yet (the interpreter meanwhile)";
                    self.stats.ends[9] += 1;
                    end = (ENDS[9], "");
                    break;
                }
                Run::Loud => {
                    why = "its bytes cannot be read without a trace now (a busy die, a bank the MCU holds)";
                    self.stats.ends[10] += 1;
                    end = (ENDS[10], "");
                    break;
                }
            }
        }
        if done == 0 {
            self.note(why);
            self.census_offer(why, core, bus);
            return Err(why);
        }
        if self.opts.diag_ends {
            self.census_start(bus, end);
        }
        Ok(done)
    }

    /// Runs the core for at most `budget` bundles: translated blocks wherever one runs, the interpreter elsewhere.
    /// Returns the steps run (fewer when the core stopped).
    pub fn run<B: C55xBus + Ram + 'static>(&mut self, core: &mut Lead3<B>, bus: &mut B, budget: u64) -> u64 {
        let mut done = 0;
        while done < budget {
            if let Ok(n) = self.try_run(core, bus, budget - done, None) {
                done += n;
                continue;
            }
            match core.step(bus) {
                Step::Stopped => break,
                Step::Ran | Step::Idle => done += 1,
            }
        }
        done
    }
}
