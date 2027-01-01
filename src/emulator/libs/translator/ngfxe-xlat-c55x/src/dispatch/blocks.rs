// SPDX-License-Identifier: MPL-2.0

//! **The core's side** ([`ngfxe_cpu_c55x::xlat::Blocks`]): the run-ahead loop's offers ([`DispatchOptions::min_start`],
//! the quick refusal, the offer's checks, then a chain), the profile and the warm start, and the report.

use super::*;

/// A profile entry's identity as the warm start compares them: its pc, its key's words, its entry checks.
type ProfileId<'a> = (u32, [u64; 5], &'a [(ngfxe_xlat::field::Field, i64)]);

fn id_of(e: &crate::cache::ProfileEntry) -> ProfileId<'_> {
    (e.pc, e.key.words(), &e.checks)
}

/// **The translator in the core's runs**: [`Dispatcher::try_run_to`] where the run-ahead loop offers it the next
/// bundles (`ngfxe_cpu_c55x::Lead3::run_ahead_with`), with a budget in cycles ([`front::Unit::Cycles`]).
impl<B: C55xBus + Ram + 'static, E: Executor<C55x<R>>, R: Geometry> ngfxe_cpu_c55x::xlat::Blocks<B>
    for Dispatcher<E, R>
{
    fn run_blocks(&mut self, core: &mut Lead3<B>, bus: &mut B, limit: u64, edge: u64) -> u64 {
        // the cold filter's refusals first, before the dispatcher's frame (most offers in a call): a run nearly at its
        // limit, a pc not hot yet or whose block is being made (the same rule the core's loop applies when lent it)
        self.sync_filter();
        self.filter.at_rate(core.clock());
        if self.filter.refuse(core.clock(), limit, core.regs().pc) {
            return 0;
        }
        self.offered(core, bus, limit, edge)
    }

    /// The filter lent to the core's run, synced with the options and the makings in flight; the spare takes its place
    /// until [`ngfxe_cpu_c55x::xlat::Blocks::return_filter`]. None while lent.
    fn lend_filter(&mut self) -> Option<Box<OfferFilter>> {
        self.sync_filter();
        let spare = self.spare.take()?;
        Some(core::mem::replace(&mut self.filter, spare))
    }

    fn return_filter(&mut self, filter: Box<OfferFilter>) {
        self.spare = Some(core::mem::replace(&mut self.filter, filter));
    }

    fn private_runs(&self) -> bool {
        self.opts.front.bus.has(front::BusRules::PRIVATE_RUNS)
    }

    fn private_run(&mut self, on: bool) {
        Dispatcher::private_run(self, on);
    }

    fn watch(&mut self, words: &[(u32, u32)]) -> bool {
        Dispatcher::watch(self, words)
    }

    /// An offer the lent filter `lent` did not refuse: `lent` is swapped in for the offer, and the makings in flight are
    /// noted in it after.
    fn run_offered(
        &mut self,
        core: &mut Lead3<B>,
        bus: &mut B,
        limit: u64,
        edge: u64,
        lent: &mut Box<OfferFilter>,
    ) -> u64 {
        core::mem::swap(&mut self.filter, lent);
        let n = self.offered(core, bus, limit, edge);
        self.filter.away = !self.jobs.is_empty() || !self.pending.is_empty();
        core::mem::swap(&mut self.filter, lent);
        n
    }

    /// The poll wait's port: sets [`front::FrontOptions::poll_port`] for the blocks made from now on and drops every
    /// block over the bytes at `head` (parked ones too: their code is made again under the rule). Makings in flight keep
    /// the options they were sent with; the caller hands such a block here again when the machine reads the port.
    fn poll_port(&mut self, port: Option<u16>, head: u32) {
        self.opts.front.poll_port = port;
        if port.is_some() && self.cache.drop_over(head, head.wrapping_add(8)) != 0 {
            self.drop_links();
        }
    }

    /// The cache's profile ([`Cache::profile_bytes`], `XLP3`): every (pc, key, entry checks) made, plus the warm start's
    /// entries not made yet, so a profile kept again loses none.
    fn profile(&self) -> Vec<u8> {
        if self.warm_profile.is_empty() {
            return self.cache.profile_bytes();
        }
        crate::cache::profile_bytes(&self.known())
    }

    /// The same for another translator of this code, which has been told some of it.
    fn profile_since(&self, told: &mut Option<usize>, most: usize) -> Vec<u8> {
        let made = self.cache.profile();
        let Some(n) = told.map(|n| if n > made.len() { 0 } else { n }) else {
            *told = Some(made.len());
            return crate::cache::profile_bytes(crate::cache::profile_within(&self.known(), most));
        };
        let new = crate::cache::profile_within(&made[n..], most);
        *told = Some(n + new.len());
        if new.is_empty() {
            return Vec::new();
        }
        crate::cache::profile_bytes(new)
    }

    fn runs_anew(&mut self) {
        self.cache.runs_anew();
    }

    fn ran(&self, most: usize) -> ngfxe_cpu_c55x::xlat::Ran {
        let ran = self.cache.ran();
        let entries: Vec<_> = ran.iter().map(|r| r.1.clone()).collect();
        let told = crate::cache::profile_within(&entries, most);
        ngfxe_cpu_c55x::xlat::Ran {
            blocks: ran.len(),
            profile: crate::cache::profile_bytes(told),
            named: told.len(),
            code: ran[..told.len()]
                .iter()
                .flat_map(|r| r.0.span.iter().copied())
                .collect(),
        }
    }

    /// **The warm start**: `profile`'s (pc, key)s ([`crate::cache::parse_profile`]: `XLP3`) are hot from now, each block
    /// made at its first meeting from the state and code then, instead of after [`DispatchOptions::hot`] meetings.
    /// Nothing is made here: a run from power-on has not loaded the code yet, and making every block at once held the
    /// browser's worker 4.4 s in V8 ([`DispatchOptions::warm_ahead`] makes them ahead later). Several profiles back to
    /// back are their union, each entry once ([`crate::cache::parse_profiles`]: a phone's own and its DSP program's),
    /// and one given later adds what is new to it. Returns whether it read as a profile with entries.
    fn warm_from(&mut self, profile: &[u8]) -> bool {
        match crate::cache::parse_profiles(profile) {
            Some(mut p) if !p.is_empty() => {
                self.keep_new(&mut p);
                for e in &p {
                    self.preheat(e.pc, e.key);
                }
                self.warm_profile.append(&mut p);
                true
            }
            _ => false,
        }
    }

    fn make_named(&mut self, core: &mut Lead3<B>, bus: &mut B) -> bool {
        self.names_made(core, bus)
    }

    /// **Taken to another core**: the code epoch and the configuration it last met forgotten, so the next offer's sync
    /// keeps every block checked by content at its next entry and marks its pages in that core; the entry records and
    /// the instruction cache's mirror start again.
    fn rebind(&mut self) {
        self.epoch = CodeEpoch {
            writes: u64::MAX,
            flushes: u64::MAX,
        };
        self.marks = u64::MAX;
        self.cfg_ok = None;
        self.cache_seen = u64::MAX;
        self.forget_entries();
    }

    /// The executor's makings and compiles in flight.
    fn in_flight(&self) -> usize {
        self.exec.in_flight()
    }

    /// The live variants.
    fn blocks(&self) -> usize {
        self.cache.len()
    }

    /// The executor's wait ([`Executor::settle`]).
    fn settle(&mut self, budget_us: u64) -> usize {
        self.exec.settle(budget_us)
    }

    /// [`DispatchOptions::makings`](super::DispatchOptions::makings) from now on: [`MAKINGS`] or no limit.
    fn few_makings(&mut self, on: bool) {
        self.opts.makings = if on { MAKINGS } else { 0 };
    }

    /// Records kept of the blocks made from now on ([`Dispatcher::record`]).
    fn keep_records(&mut self, on: bool) {
        self.record(on);
    }

    /// The records of its blocks ([`Dispatcher::records`]) as bytes, the wire's version and the C55x's tag first.
    fn store_bytes(&self) -> Vec<u8> {
        records_bytes::<C55x<R>>(&self.records())
    }

    /// How many records it holds ([`Dispatcher::record_count`]).
    fn store_records(&self) -> usize {
        self.record_count()
    }

    /// Whether a store's records read ([`records_of`]).
    fn reads_store(&self, bytes: &[u8]) -> bool {
        records_of::<C55x<R>>(bytes).is_some()
    }

    /// A store's records taken ([`Dispatcher::preload`]); another build's or another guest's bytes refused whole.
    fn take_store(&mut self, bytes: &[u8]) -> bool {
        match records_of::<C55x<R>>(bytes) {
            Some(recs) => {
                self.preload(recs);
                true
            }
            None => false,
        }
    }

    /// The counts ([`Stats`]), then why no block ran, commonest first.
    fn report(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let s = self.stats();
        writeln!(
            out,
            "xlat      {} block entries ({} linked, {} of them in the blocks' code, {} at a resume point), {} bundle(s) \
             and {} instruction(s) run translated; {} block(s) made ({} IR instructions), {} failed, {} in the cache; \
             {} content check(s), {} dropped, {} flush(es), {} from a store; exits: {} variant, {} end, {} side; {} \
             link(s) set in the code",
            s.entries,
            s.linked,
            s.hops,
            s.resumed,
            s.steps,
            s.instrs,
            s.translated,
            s.ir,
            s.failed,
            self.cache.len(),
            s.verified,
            s.dropped,
            s.flushes,
            s.loaded,
            s.exits[0],
            s.exits[1],
            s.exits[2],
            s.links_set
        )?;
        if s.jobs != 0 {
            writeln!(
                out,
                "xlat      made off the machine's thread: {} block(s) from {} making(s) ({} made again with more bundles),                  {} after a flush dropped, {} put off, {} away now",
                s.made_away,
                s.jobs - s.rounds,
                s.rounds,
                s.stale_jobs,
                s.put_off,
                self.jobs.len()
            )?;
        }
        if s.fills != 0 {
            writeln!(
                out,
                "xlat      the instruction cache's misses filled in the blocks: {} line(s)",
                s.fills
            )?;
        }
        if !self.warm_profile.is_empty() {
            let made: alloc::collections::BTreeSet<(u32, [u64; 5])> =
                self.cache.profile().iter().map(|e| (e.pc, e.key.words())).collect();
            let n = self
                .warm_profile
                .iter()
                .filter(|e| made.contains(&(e.pc, e.key.words())))
                .count();
            writeln!(
                out,
                "xlat      the warm start: a profile of {} entries hot from the start, {n} of them made ({} handed off \
                 ahead of their first meeting)",
                self.warm_profile.len(),
                s.warm_ahead
            )?;
        }
        for (why, n) in s.why.iter().take(12) {
            writeln!(out, "xlat        {n:>12} no block: {why}")?;
        }
        writeln!(
            out,
            "xlat      chains' first blocks: {} from the entry table, {} by the cache's lookup, {} at a resume point found, \
             {} made; {} link(s) made with checks of the state, {} swapped with their exit's other successor, {} found \
             again after a refusal; {}              step(s) crossed by the chains; blocks dropped as useless {}, tried {} and kept {}, taken back from the park {}",
            s.firsts[0],
            s.firsts[1],
            s.firsts[2],
            s.firsts[3],
            s.dynamic,
            s.swapped,
            s.relinked,
            s.crossed,
            self.cache.dropped_useless,
            s.trials,
            s.trials_kept,
            self.cache.unparked
        )?;
        writeln!(
            out,
            "xlat      the first looks' slow path: {} with no record of the pair, {} with a record not enough; {} side \
             exit(s) followed; {} lookup(s) of an exit's successor that found nothing, {} not made again",
            s.slow[0], s.slow[1], s.side_follows, s.misses[0], s.misses[1]
        )?;
        if s.short != 0 {
            writeln!(
                out,
                "xlat      offers refused nearly at a run's limit (fewer than {} cycles left): {}",
                self.opts.min_start, s.short
            )?;
        }
        if s.lookups != 0 {
            writeln!(
                out,
                "xlat      the run loop's lookups: {} block(s) the runs went on to from the entry records",
                s.lookups
            )?;
        }
        for (why, n) in ENDS.iter().zip(s.ends) {
            if n != 0 {
                writeln!(out, "xlat        {n:>12} chains ended: {why}")?;
            }
        }
        let mut f: Vec<_> = self.followed.iter().map(|(a, b)| (*b, *a)).collect();
        f.sort_by(|a, b| b.cmp(a));
        for (n, why) in &f {
            writeln!(out, "xlat        {n:>12} links the dispatcher followed itself: {why}")?;
        }
        let mut w: Vec<_> = self.end_whys.iter().map(|(a, b)| (*b, *a)).collect();
        w.sort_by(|a, b| b.cmp(a));
        for (n, why) in w.iter().take(40) {
            writeln!(out, "xlat        {n:>12} chains ended at a pc with no block: {why}")?;
        }
        let mut w: Vec<_> = self.census.computed_whys.iter().map(|(a, b)| (*b, *a)).collect();
        w.sort_by(|a, b| b.cmp(a));
        for (n, why) in w.iter().take(12) {
            writeln!(
                out,
                "xlat        {n:>12} chains ended at a computed pc with no block: {why}"
            )?;
        }
        let mut w: Vec<_> = self.census.refused_fields.iter().map(|(a, b)| (*b, *a)).collect();
        w.sort_by(|a, b| b.cmp(a));
        for (n, f) in w.iter().take(12) {
            writeln!(
                out,
                "xlat        {n:>12} targets that refused the state at a link, by their first entry check: {f}"
            )?;
        }
        // the census of chain starts: by what began each
        let mut c: Vec<_> = self.census.starts.iter().map(|(k, n)| (*n, *k)).collect();
        c.sort_by(|a, b| b.cmp(a));
        let all: u64 = c.iter().map(|x| x.0).sum();
        if all != 0 {
            writeln!(out, "xlat      chain starts by what began them: {all} in all")?;
        }
        for (n, (cause, detail)) in c.iter().take(60) {
            let detail = if detail.is_empty() {
                alloc::string::String::new()
            } else {
                alloc::format!(" -- {detail}")
            };
            writeln!(out, "xlat        {n:>12} chain starts: {cause}{detail}")?;
        }
        for (name, rows) in [
            ("chains ended at a bundle the frontend gave up", &self.census.end_rows),
            (
                "bundles interpreted where the frontend gave up",
                &self.census.offer_rows,
            ),
        ] {
            let mut c: Vec<_> = rows.iter().map(|(k, n)| (*n, *k)).collect();
            c.sort_by(|a, b| b.cmp(a));
            for (n, (why, a, b)) in c.iter().take(60) {
                let b = if b.is_empty() {
                    alloc::string::String::new()
                } else {
                    alloc::format!(" || {b}")
                };
                writeln!(out, "xlat        {n:>12} {name}: {why} -- {a}{b}")?;
            }
        }
        if self.opts.diag_sides {
            let mut v: Vec<_> = self.sides.values().copied().collect();
            v.sort_by_key(|x| core::cmp::Reverse(x.2));
            for (at, flags, n) in v.iter().take(24) {
                let io = match flags {
                    1 => " (a block that reaches the I/O space)",
                    2 => " (at its first bundle)",
                    3 => " (a block that reaches the I/O space, at its first bundle)",
                    _ => "",
                };
                match at {
                    Some(a) => writeln!(
                        out,
                        "xlat        {n:>12} side exits: the guard at {}:{}{io}",
                        a.file(),
                        a.line()
                    )?,
                    None => writeln!(
                        out,
                        "xlat        {n:>12} side exits: a refused access or another exit made directly{io}"
                    )?,
                }
            }
        }
        if self.opts.dump_hot > 0 {
            let mut vs: Vec<_> = self.cache.variants().collect();
            vs.sort_by_key(|v| core::cmp::Reverse(v.runs * u64::from(v.bundles)));
            for v in vs.iter().take(self.opts.dump_hot as usize) {
                writeln!(
                    out,
                    "xlat      hot block at {:06X}: runs {} ({} at its first bundle), bundles {}, end `{}`, IR {}",
                    v.pc,
                    v.runs,
                    v.zero,
                    v.bundles,
                    v.end,
                    v.func.as_ref().map_or(0, ngfxe_xlat::ir::Func::size)
                )?;
                if let Some(f) = v.func.as_ref() {
                    out.write_str(&ngfxe_xlat::ir::dump(f))?;
                    // the block's code as wire bytes (a measurement tool lowers it again)
                    out.write_str("xlat      hot block's code ")?;
                    for b in ngfxe_xlat::wire::func_bytes(f) {
                        write!(out, "{b:02x}")?;
                    }
                    out.write_str(
                        "
",
                    )?;
                }
            }
        }
        self.exec.report(out)
    }

    fn hold(&mut self, was: &[(u32, u32)], now: &[(u32, u32)]) -> bool {
        Dispatcher::hold(self, was, now)
    }
}

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// Leaves in `p`, each entry there once as [`crate::cache::parse_profiles`] gives them, those of no block made and
    /// not in the warm start. The known ones are looked for in `p` and never sorted: a DSP that goes between two cores
    /// brings one or two new entries at a time to thousands known, many times a second.
    fn keep_new(&self, p: &mut Vec<crate::cache::ProfileEntry>) {
        let mut pcs: Vec<u32> = p.iter().map(|e| e.pc).collect();
        pcs.sort_unstable();
        let mut new: alloc::collections::BTreeMap<ProfileId<'_>, usize> =
            p.iter().enumerate().map(|(i, e)| (id_of(e), i)).collect();
        let mut known = alloc::vec![false; p.len()];
        for e in self.cache.profile().iter().chain(&self.warm_profile) {
            if pcs.binary_search(&e.pc).is_ok()
                && let Some(i) = new.remove(&id_of(e))
            {
                known[i] = true;
            }
        }
        let mut known = known.into_iter();
        p.retain(|_| known.next() == Some(false));
    }

    /// Every block made, then the warm start's entries not made yet.
    fn known(&self) -> Vec<crate::cache::ProfileEntry> {
        let mut all = self.cache.profile().to_vec();
        if !self.warm_profile.is_empty() {
            let made: alloc::collections::BTreeSet<ProfileId<'_>> = self.cache.profile().iter().map(id_of).collect();
            all.extend(self.warm_profile.iter().filter(|e| !made.contains(&id_of(e))).cloned());
        }
        all
    }

    /// **The rest of an offer** the cold filter did not refuse (from `Blocks::run_blocks` and `Blocks::run_offered`):
    /// the offer's checks, then a chain or the dispatcher's look.
    #[inline]
    fn offered<B: C55xBus + Ram + 'static>(&mut self, core: &mut Lead3<B>, bus: &mut B, limit: u64, edge: u64) -> u64 {
        // in a run apart, the granules saved since the last offer are the blocks' to write
        if self.private.is_some() {
            self.take_saved(bus);
        }
        if self.opts.front.unit == front::Unit::Cycles && limit > core.clock().local {
            // the core's readiness, its steady state, the entry record's refusal and the key
            if let Some(pre) = self.offer(core, bus) {
                if let Some(why) = self.offer_refused(core, &pre) {
                    self.note(why);
                    self.census_offer(why, core, bus);
                    return 0;
                }
                return self
                    .chain(core, bus, Budget::Ticks(limit, edge), None, Some(&pre))
                    .unwrap_or(0);
            }
        }
        self.try_run_to(core, bus, limit, edge, None).unwrap_or(0)
    }
}
